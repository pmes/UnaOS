//! The global object (HTML §7.2 Window) and the Window-level APIs: Location (§7.10.4), History
//! (§7.7.2), Navigator (§8.9), Screen (CSSOM View), the timers (§8.6) on Aether's page event loop,
//! `requestAnimationFrame` (§8.10), `queueMicrotask` (§8.7), `matchMedia` over css_core's media query
//! evaluator, `atob`/`btoa` (§8.3), `reportError`, the console, `performance.now()`; and the
//! Document members that belong to the page rather than the tree (`readyState`, `currentScript`,
//! `cookie`, `write`, `defaultView`, `activeElement`, …).
//!
//! Following WebIDL §3.7.2 for [Global] interfaces, Window's operations and attributes are own
//! properties of the global object; its prototype chain is Window.prototype → WindowProperties (the
//! named-properties object: `window.foo` finds `<div id=foo>`) → EventTarget.prototype.

/// AETHERFRAMES (SR83): the browsing-context tree's script half (nested realms, `contentWindow`,
/// `postMessage`, the cross-origin WindowProxy subset) — `js/frames.rs`, declared here beside the
/// Window it extends.
#[path = "frames.rs"]
pub mod frames;

use super::dom::{self, iface, register_iface, with_doc, wrap};
use super::idl::{self, *};
use super::{navigation, page, TargetKey};
use html_core::url;
use js_core::builtins::host::Timer;
use js_core::vm::*;

/// History (§7.7.2) wired to the tab's session history (AETHERCHROME, SR84) — see `js/history.rs`.
#[path = "history.rs"]
pub mod history;

thread_local! {
    /// `devicePixelRatio`: the tab's page zoom (AETHERCHROME, SR84) — Chromium reports zoom × the
    /// screen's scale; the shell's surface is 1:1, so it is the zoom alone.
    static DPR: std::cell::Cell<f64> = const { std::cell::Cell::new(1.0) };
}

/// The engine sets the zoom it lays the page out at (`AetherEngine::set_zoom_pct`).
pub fn set_device_pixel_ratio(r: f64) {
    DPR.with(|d| d.set(if r.is_finite() && r > 0.0 { r } else { 1.0 }));
}

// =================================================================================================
// Timers (HTML §8.6) — the callbacks live in `vm.timers` (GC-traced); the schedule is the page clock
// =================================================================================================

fn timer_common(vm: &mut Vm, ctx: &CallCtx, repeat: bool) -> JsResult<Value> {
    let handler = arg(vm, ctx, 0);
    // A non-callable handler is compiled as script source when it fires (HTML: "timer handler").
    let callback = if vm.is_callable(&handler) { handler } else { Value::String(vm.to_string(&handler)?) };
    let t = arg(vm, ctx, 1);
    let d = if t.is_undefined() { 0.0 } else { vm.to_number(&t)? };
    let mut delay = if d.is_finite() && d > 0.0 { d.min(2_147_483_647.0) } else { 0.0 };
    if repeat {
        delay = delay.max(4.0);
    }
    let args: Vec<Value> = (2..ctx.argc).map(|i| arg(vm, ctx, i)).collect();
    // HTML §8.6 timer nesting: a timer armed by a timer task is one level deeper, and past level 5 a
    // timeout under 4 ms is clamped to 4 ms (a zero-delay re-arming chain cannot spin a frozen clock).
    let level = page(|p| p.timer_nesting).unwrap_or(0);
    if level > 5 && delay < 4.0 {
        delay = 4.0;
    }
    vm.timer_seq = vm.timer_seq.wrapping_add(1).max(1);
    let id = vm.timer_seq;
    page(|p| p.timer_levels.insert(id, level + 1));
    let now = crate::event_loop::now_ms() as f64;
    vm.timers.push(Timer { id, due: now + delay, seq: id as u64, callback, args, interval: if repeat { Some(delay) } else { None } });
    crate::event_loop::set_armed(vm.timers.len());
    Ok(num(id as f64))
}

fn set_timeout(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    timer_common(vm, ctx, false)
}

fn set_interval(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    timer_common(vm, ctx, true)
}

fn clear_timer(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let v = arg(vm, ctx, 0);
    let id = vm.to_number(&v)?;
    if id.is_finite() && id > 0.0 {
        let id = id as u32;
        vm.timers.retain(|t| t.id != id);
        page(|p| p.timer_levels.remove(&id));
        crate::event_loop::set_armed(vm.timers.len());
    }
    Ok(Value::Undefined)
}

// =================================================================================================
// requestAnimationFrame, queueMicrotask
// =================================================================================================

fn request_animation_frame(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    need(vm, ctx, 1, "Window", "requestAnimationFrame")?;
    let cb = arg(vm, ctx, 0);
    if !vm.is_callable(&cb) {
        return vm.throw_type("Failed to execute 'requestAnimationFrame' on 'Window': The callback provided as parameter 1 is not a function.");
    }
    let r = root(vm, cb);
    let id = page(|p| {
        p.raf_seq += 1;
        p.raf.push((p.raf_seq, r));
        p.raf_seq
    });
    Ok(num(id as f64))
}

fn cancel_animation_frame(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = vm.to_number(&arg(vm, ctx, 0))? as u32;
    let r = page(|p| {
        // A callback of the frame now running that has not run yet is canceled too.
        p.raf_cancelled.insert(id);
        let i = p.raf.iter().position(|(h, _)| *h == id)?;
        Some(p.raf.remove(i).1)
    });
    if let Some(r) = r {
        unroot(vm, r);
    }
    Ok(Value::Undefined)
}

/// Runs the animation-frame callbacks in at most `passes` passes (HTML "run the animation frame
/// callbacks"): each pass takes the callbacks registered before it began; one re-registering itself
/// every frame is an animation loop and stops when the passes run out.
pub fn drain_raf(vm: &mut Vm, passes: u32) {
    for _ in 0..passes {
        if super::engine_poisoned() {
            return;
        }
        if run_raf_pass(vm) == 0 {
            return;
        }
    }
    // What is still registered after the last pass is an animation loop: dropped.
    let left: Vec<(u32, usize)> = page(|p| std::mem::take(&mut p.raf));
    for (_, r) in left {
        unroot(vm, r);
    }
}

/// One animation frame: advances the page clock a frame and runs the callbacks registered before it.
pub fn run_raf_pass(vm: &mut Vm) -> usize {
    if page(|p| p.behind) { return 0; } let batch: Vec<(u32, usize)> = page(|p| {
        p.raf_cancelled.clear();
        std::mem::take(&mut p.raf)
    });
    if batch.is_empty() {
        return 0;
    }
    if crate::event_loop::clock_frozen() { crate::event_loop::advance_clock(16); } // AETHERSCROLLEVENTRAFTIMING (SR1215): virtual time only; a live frame's callbacks read the real clock
    // One timestamp for every callback of the frame (HTML §8.1.7.3 step "run the animation frame
    // callbacks" passes the frame's `now`); each callback is its own "invoke a callback", so the
    // microtasks it queues run before the next one.
    let ts = super::events::now_hr();
    let n = batch.len();
    for (h, r) in batch {
        let cb = idl::rooted(vm, r);
        unroot(vm, r);
        if page(|p| p.raf_cancelled.contains(&h)) {
            continue;
        }
        super::invoke(vm, "raf-callback", &cb, &Value::Undefined, &[num(ts)]);
    }
    page(|p| p.raf_cancelled.clear());
    n
}

fn microtask_trampoline(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let cb = vm.native_slot(ctx.callee, 0);
    if let Err(e) = vm.call(&cb, &Value::Undefined, &[]) {
        if vm.terminated {
            return Err(e);
        }
        super::events::report_exception(vm, &e);
    }
    Ok(Value::Undefined)
}

fn queue_microtask(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    need(vm, ctx, 1, "Window", "queueMicrotask")?;
    let cb = arg(vm, ctx, 0);
    if !vm.is_callable(&cb) {
        return vm.throw_type("Failed to execute 'queueMicrotask' on 'Window': The callback provided as parameter 1 is not a function.");
    }
    let fp = vm.intr().function_proto;
    let t = vm.make_native_with("", 0, microtask_trampoline, false, Some(fp), vec![cb]);
    vm.jobs.push_back(Job::Call { func: Value::Object(t), this: Value::Undefined, args: Vec::new() });
    Ok(Value::Undefined)
}

// =================================================================================================
// Console
// =================================================================================================

fn console_format(vm: &mut Vm, ctx: &CallCtx, from: usize) -> String {
    let mut out = String::new();
    let mut i = from;
    if from < ctx.argc {
        if let Value::String(f) = arg(vm, ctx, from) {
            let fmt = f.to_rust();
            if fmt.contains('%') {
                i += 1;
                let mut chars = fmt.chars().peekable();
                while let Some(c) = chars.next() {
                    if c == '%' {
                        match chars.peek().copied() {
                            Some(k @ ('s' | 'd' | 'i' | 'f' | 'o' | 'O' | 'c')) => {
                                chars.next();
                                if k == 'c' {
                                    i += 1;
                                    continue;
                                }
                                if i < ctx.argc {
                                    let a = arg(vm, ctx, i);
                                    i += 1;
                                    match k {
                                        'd' | 'i' => {
                                            let n = vm.to_number(&a).unwrap_or(f64::NAN);
                                            out.push_str(&if n.is_finite() { format!("{}", n.trunc() as i64) } else { "NaN".into() });
                                        }
                                        'f' => {
                                            let n = vm.to_number(&a).unwrap_or(f64::NAN);
                                            js_core::builtins::host::inspect(vm, &num(n), 0, &mut out);
                                        }
                                        's' => match &a {
                                            Value::String(s) => out.push_str(&s.to_rust()),
                                            other => js_core::builtins::host::inspect(vm, other, 0, &mut out),
                                        },
                                        _ => js_core::builtins::host::inspect(vm, &a, 1, &mut out),
                                    }
                                } else {
                                    out.push('%');
                                    out.push(k);
                                }
                                continue;
                            }
                            Some('%') => {
                                chars.next();
                                out.push('%');
                                continue;
                            }
                            _ => {}
                        }
                    }
                    out.push(c);
                }
            }
        }
    }
    while i < ctx.argc {
        if !out.is_empty() {
            out.push(' ');
        }
        let a = arg(vm, ctx, i);
        js_core::builtins::host::inspect(vm, &a, 0, &mut out);
        i += 1;
    }
    out
}

fn console_method(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    // AETHERDEVTOOLS3 (SR128): console §1.2 (count, countReset), §1.3 (group, groupCollapsed, groupEnd),
    // §1.4 (time, timeLog, timeEnd) and §1.1.7 `table` as a text table. The group depth, the counters and
    // the timers are the console's own state, kept per document: a new page URL, or a page console shorter
    // than it was at the last call (a new document of the same URL), starts them over.
    struct ConsoleState {
        page: String,
        lines: usize,
        depth: usize,
        counts: Vec<(String, u64)>,
        timers: Vec<(String, std::time::Instant)>,
    }
    thread_local! {
        static STATE: std::cell::RefCell<ConsoleState> = const {
            std::cell::RefCell::new(ConsoleState { page: String::new(), lines: 0, depth: 0, counts: Vec::new(), timers: Vec::new() })
        };
    }
    // AETHERWPT2 (SR135): the label is a DOMString argument (console §1.2, §1.4) — its conversion's exception
    // propagates to the caller (console-label-conversion), it is not swallowed into "default".
    fn label_of(vm: &mut Vm, ctx: &CallCtx) -> JsResult<String> {
        match arg(vm, ctx, 0) {
            Value::Undefined => Ok("default".to_string()),
            v => Ok(vm.to_string(&v)?.to_rust()),
        }
    }
    fn key_text(k: &PropertyKey) -> Option<String> {
        match k {
            PropertyKey::Index(i) => Some(i.to_string()),
            PropertyKey::Str(s) => Some(s.to_rust()),
            PropertyKey::Sym(_) => None,
        }
    }
    fn cell(vm: &Vm, v: &Value) -> String {
        let mut out = String::new();
        js_core::builtins::host::inspect(vm, v, 1, &mut out);
        out
    }
    /// console §1.1.7: rows are the data's own enumerable keys; a row that is an object contributes its own
    /// enumerable keys as columns (first seen first, or the `properties` list), any other row a `Values` cell.
    fn table(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Option<String>> {
        let Value::Object(data) = arg(vm, ctx, 0) else { return Ok(None) };
        let only: Option<Vec<String>> = match arg(vm, ctx, 1) {
            Value::Object(p) if vm.is_array(&Value::Object(p))? => {
                let mut cols = Vec::new();
                for k in vm.enumerable_own_keys(p)? {
                    let v = vm.get(p, &k)?;
                    cols.push(vm.to_string(&v)?.to_rust());
                }
                Some(cols)
            }
            _ => None,
        };
        let mut cols: Vec<String> = only.clone().unwrap_or_default();
        let mut values_col = false;
        let mut rows: Vec<(String, Vec<(String, String)>, Option<String>)> = Vec::new();
        for k in vm.enumerable_own_keys(data)? {
            let Some(name) = key_text(&k) else { continue };
            let v = vm.get(data, &k)?;
            match &v {
                Value::Object(o) if !vm.is_callable(&v) => {
                    let mut cells = Vec::new();
                    for ck in vm.enumerable_own_keys(*o)? {
                        let Some(cn) = key_text(&ck) else { continue };
                        if only.as_ref().is_some_and(|c| !c.contains(&cn)) {
                            continue;
                        }
                        let cv = vm.get(*o, &ck)?;
                        if !cols.contains(&cn) {
                            cols.push(cn.clone());
                        }
                        cells.push((cn, cell(vm, &cv)));
                    }
                    rows.push((name, cells, None));
                }
                _ => {
                    values_col = true;
                    rows.push((name, Vec::new(), Some(cell(vm, &v))));
                }
            }
        }
        let mut header = vec!["(index)".to_string()];
        header.extend(cols.iter().cloned());
        if values_col {
            header.push("Values".to_string());
        }
        let body: Vec<Vec<String>> = rows
            .into_iter()
            .map(|(name, cells, value)| {
                let mut r = vec![name];
                for c in &cols {
                    r.push(cells.iter().find(|(n, _)| n == c).map(|(_, v)| v.clone()).unwrap_or_default());
                }
                if values_col {
                    r.push(value.unwrap_or_default());
                }
                r
            })
            .collect();
        let widths: Vec<usize> = (0..header.len())
            .map(|i| std::iter::once(&header[i]).chain(body.iter().map(|r| &r[i])).map(|c| c.chars().count()).max().unwrap_or(0))
            .collect();
        let rule = |l: &str, m: &str, r: &str| format!("{l}{}{r}", widths.iter().map(|w| "─".repeat(w + 2)).collect::<Vec<_>>().join(m));
        let row = |cells: &[String]| {
            let inner: Vec<String> = cells.iter().zip(&widths).map(|(c, w)| format!(" {c}{} ", " ".repeat(w - c.chars().count()))).collect();
            format!("│{}│", inner.join("│"))
        };
        let mut out = vec![rule("┌", "┬", "┐"), row(header.as_slice()), rule("├", "┼", "┤")];
        out.extend(body.iter().map(|r| row(r.as_slice())));
        out.push(rule("└", "┴", "┘"));
        Ok(Some(out.join("\n")))
    }

    let level = callee_str(vm, ctx);
    let (url, lines) = (super::page_url(), page(|p| p.console.len()));
    STATE.with(|st| {
        let mut st = st.borrow_mut();
        if st.page != url || lines < st.lines {
            *st = ConsoleState { page: url, lines, depth: 0, counts: Vec::new(), timers: Vec::new() };
        }
    });
    let mut lv = match level.as_str() {
        "warn" => 1,
        "error" => 2,
        "debug" | "trace" => 3,
        "info" | "count" => 4,
        _ => 0,
    };
    let now = std::time::Instant::now();
    let msg = match level.as_str() {
        "trace" => {
            // JSPOS (SR127): console.trace() prints the frames under its message (console §1.3.8).
            let m = console_format(vm, ctx, 0);
            Some(format!("{}\n{}", if m.is_empty() { "console.trace".to_string() } else { m }, vm.stack_trace_at().to_rust()))
        }
        "table" => match table(vm, ctx)? {
            Some(t) => Some(t),
            None => Some(console_format(vm, ctx, 0)),
        },
        "group" | "groupCollapsed" => {
            let m = console_format(vm, ctx, 0);
            Some(if m.is_empty() { format!("console.{level}") } else { m })
        }
        "groupEnd" => None,
        "count" | "countReset" => {
            let label = label_of(vm, ctx)?;
            STATE.with(|st| {
                let mut st = st.borrow_mut();
                let at = st.counts.iter().position(|(l, _)| *l == label);
                match (level.as_str(), at) {
                    ("count", Some(i)) => {
                        st.counts[i].1 += 1;
                        Some(format!("{label}: {}", st.counts[i].1))
                    }
                    ("count", None) => {
                        st.counts.push((label.clone(), 1));
                        Some(format!("{label}: 1"))
                    }
                    (_, Some(i)) => {
                        st.counts[i].1 = 0;
                        None
                    }
                    (_, None) => {
                        lv = 1;
                        Some(format!("Count for '{label}' does not exist"))
                    }
                }
            })
        }
        "time" | "timeLog" | "timeEnd" => {
            let label = label_of(vm, ctx)?;
            let extra = if level == "timeLog" { console_format(vm, ctx, 1) } else { String::new() };
            STATE.with(|st| {
                let mut st = st.borrow_mut();
                let at = st.timers.iter().position(|(l, _)| *l == label);
                match (level.as_str(), at) {
                    ("time", Some(_)) => {
                        lv = 1;
                        Some(format!("Timer '{label}' already exists"))
                    }
                    ("time", None) => {
                        st.timers.push((label, now));
                        None
                    }
                    (_, None) => {
                        lv = 1;
                        Some(format!("Timer '{label}' does not exist"))
                    }
                    (which, Some(i)) => {
                        let ms = now.duration_since(st.timers[i].1).as_secs_f64() * 1000.0;
                        if which == "timeEnd" {
                            st.timers.remove(i);
                        }
                        Some(if extra.is_empty() { format!("{label}: {ms:.3} ms") } else { format!("{label}: {ms:.3} ms {extra}") })
                    }
                }
            })
        }
        _ => Some(console_format(vm, ctx, 0)),
    };
    let depth = STATE.with(|st| st.borrow().depth);
    if let Some(m) = msg {
        let pad = "  ".repeat(depth);
        let text = if pad.is_empty() { m } else { m.split('\n').map(|l| format!("{pad}{l}")).collect::<Vec<_>>().join("\n") };
        super::host::console_out(lv, &text);
    }
    STATE.with(|st| {
        let mut st = st.borrow_mut();
        match level.as_str() {
            "group" | "groupCollapsed" => st.depth += 1,
            "groupEnd" => st.depth = st.depth.saturating_sub(1),
            _ => {}
        }
        st.lines = page(|p| p.console.len());
    });
    Ok(Value::Undefined)
}

fn console_assert(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    if vm.to_boolean(&arg(vm, ctx, 0)) {
        return Ok(Value::Undefined);
    }
    let rest = console_format(vm, ctx, 1);
    super::host::console_out(2, &format!("Assertion failed{}{}", if rest.is_empty() { "" } else { ": " }, rest));
    Ok(Value::Undefined)
}

fn console_noop(_vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    Ok(Value::Undefined)
}

// =================================================================================================
// Global attributes and operations
// =================================================================================================

fn global_self(vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    Ok(Value::Object(vm.realm().global))
}

fn global_document(vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    let d = dom::main_doc();
    Ok(wrap(vm, d))
}

fn global_number(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let which = callee_str(vm, ctx);
    let (w, h) = page(|p| p.viewport);
    let (sx, sy) = page(|p| p.scroll);
    Ok(num(match which.as_str() {
        "innerWidth" | "outerWidth" => w as f64,
        "innerHeight" | "outerHeight" => h as f64,
        "scrollX" | "pageXOffset" => sx,
        "scrollY" | "pageYOffset" => sy,
        "devicePixelRatio" => DPR.with(|d| d.get()),
        _ => 0.0,
    }))
}

fn global_null(_vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    Ok(Value::Null)
}

fn global_false(_vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    Ok(Value::Bool(false))
}

fn global_true(_vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    Ok(Value::Bool(true))
}

fn global_zero(_vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    Ok(num(0.0))
}

/// `window.length` (HTML §7.2.4): the number of document-tree child navigables.
fn global_frames_length(vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    Ok(num(frames::child_count(vm, crate::frames::TOP) as f64))
}

fn global_origin(_vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    let u = super::page_url();
    Ok(s(&crate::frame_identity::serialized().unwrap_or_else(|| url::Url::parse(&u).map(|u| super::html::url_part(&u, "origin")).unwrap_or_else(|_| "null".into()))))
}

fn window_open(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    frames::window_open(vm, ctx, crate::frames::TOP)
}

fn dialog_stub(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let which = callee_str(vm, ctx);
    crate::ledger::record_js(&format!("window.{which}-headless"));
    Ok(match which.as_str() {
        "confirm" => Value::Bool(false),
        "prompt" => Value::Null,
        _ => Value::Undefined,
    })
}

fn window_scroll(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let which = callee_str(vm, ctx);
    let (x, y) = frames::scroll_args(vm, ctx)?;
    super::cssom::page_scroll_to(x, y, which == "scrollBy"); // AETHERWINDOWSCROLLAPPLY (SR1177): requested; the next frame applies it through the wheel's arm
    Ok(Value::Undefined)
}

/// HTML §9.3.3 on the top window: targetOrigin, the structured clone, the incumbent window as
/// `source` (AETHERFRAMES: a nested document posting to `parent` is the source), queued on the posted
/// message task source — `frames::post_message`.
fn post_message(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    frames::post_message(vm, ctx, crate::frames::TOP)
}

fn ledger_native(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let v = arg(vm, ctx, 0);
    let name = vm.to_string(&v)?.to_rust();
    crate::ledger::record_js(super::clip(&name, 64));
    Ok(Value::Undefined)
}

fn report_error(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let e = arg(vm, ctx, 0);
    super::events::report_exception(vm, &e);
    Ok(Value::Undefined)
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn btoa(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    need(vm, ctx, 1, "Window", "btoa")?;
    let v = arg(vm, ctx, 0);
    let st = vm.to_string(&v)?;
    let mut bytes = Vec::with_capacity(st.len());
    for &u in st.units() {
        if u > 0xFF {
            return throw_dom(vm, "InvalidCharacterError", "The string to be encoded contains characters outside of the Latin1 range.");
        }
        bytes.push(u as u8);
    }
    let mut out = String::new();
    for ch in bytes.chunks(3) {
        let b = [ch[0], *ch.get(1).unwrap_or(&0), *ch.get(2).unwrap_or(&0)];
        out.push(B64[(b[0] >> 2) as usize] as char);
        out.push(B64[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if ch.len() > 1 { B64[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char } else { '=' });
        out.push(if ch.len() > 2 { B64[(b[2] & 63) as usize] as char } else { '=' });
    }
    Ok(s(&out))
}

/// HTML "forgiving-base64 decode".
pub(crate) fn atob(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    need(vm, ctx, 1, "Window", "atob")?;
    let v = arg(vm, ctx, 0);
    let st = vm.to_string(&v)?;
    let mut data: Vec<u16> = st.units().iter().copied().filter(|&c| !matches!(c, 0x09 | 0x0A | 0x0C | 0x0D | 0x20)).collect();
    if data.len() % 4 == 0 {
        if data.last() == Some(&(b'=' as u16)) {
            data.pop();
            if data.last() == Some(&(b'=' as u16)) {
                data.pop();
            }
        }
    }
    let bad = || "The string to be decoded is not correctly encoded.";
    if data.len() % 4 == 1 {
        return throw_dom(vm, "InvalidCharacterError", bad());
    }
    let mut buf: u32 = 0;
    let mut bits = 0;
    let mut out: Vec<u16> = Vec::new();
    for c in data {
        let v = match c {
            0x41..=0x5A => c - 0x41,
            0x61..=0x7A => c - 0x61 + 26,
            0x30..=0x39 => c - 0x30 + 52,
            0x2B => 62,
            0x2F => 63,
            _ => return throw_dom(vm, "InvalidCharacterError", bad()),
        } as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u16);
        }
    }
    Ok(Value::String(js_core::string::JsStr::from_units(out)))
}

fn performance_now(_vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    Ok(num(super::events::now_hr()))
}

fn performance_time_origin(_vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    let wall = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0);
    Ok(num(wall - super::events::now_hr()))
}

// ---- matchMedia (CSSOM View §4.2) over css_core's media queries

fn match_media(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    need(vm, ctx, 1, "Window", "matchMedia")?;
    let q = string(vm, &arg(vm, ctx, 0))?;
    let p = iface("MediaQueryList").unwrap().proto;
    Ok(Value::Object(mql_new(vm, p, &q))) // AETHERAUDITJSSMALLFIXES (SR1263): a platform EventTarget in the page's other_targets
}

/// Evaluates a media query list against the page viewport (the environment the cascade uses).
pub fn media_matches(q: &str) -> bool {
    let (w, h) = page(|p| p.viewport);
    let env = crate::css::media_environment(w, h);
    let cvs = css_core::parser::parse_component_values(q);
    css_core::media::parse_media_query_list(&cvs).matches(&env)
}

fn mql_matches(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let Some(o) = this_mql(vm, &ctx.this) else { return vm.throw_type("Illegal invocation") };
    let q = match slot(vm, o, 1) {
        Value::String(q) => q.to_rust(),
        _ => String::new(),
    };
    Ok(Value::Bool(media_matches(&q)))
}

fn mql_media(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let Some(o) = this_mql(vm, &ctx.this) else { return vm.throw_type("Illegal invocation") };
    let q = match slot(vm, o, 1) {
        Value::String(q) => q.to_rust(),
        _ => String::new(),
    };
    // CSSOM "serialize a media query list": normalized whitespace and lowercase keywords.
    let cvs = css_core::parser::parse_component_values(&q);
    let parts: Vec<String> = q.split(',').map(|x| x.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    let _ = cvs;
    Ok(s(&parts.join(", ")))
}

fn mql_listener(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let Some(o) = this_mql(vm, &ctx.this) else { return vm.throw_type("Illegal invocation") };
    let (name, cb) = (callee_str(vm, ctx), arg(vm, ctx, 0)); let f = idl::get(vm, o, &name)?; vm.call(&f, &Value::Object(o), &[s("change"), cb])?; // AETHERAUDITJSSMALLFIXES (SR1263): the legacy pair is add/removeEventListener("change")
    Ok(Value::Undefined)
}

// =================================================================================================
// Location (HTML §7.10.4)
// =================================================================================================

fn location_obj(vm: &mut Vm) -> Value {
    let doc = dom::main_doc();
    dom::cached(vm, doc, SO_LOCATION, |vm| {
        let p = iface("Location").unwrap().proto;
        host_obj(vm, p, T_LOCATION, vec![])
    })
}

const SO_LOCATION: u8 = 40;
const SO_HISTORY: u8 = 41;
const SO_NAVIGATOR: u8 = 42;
const SO_SCREEN: u8 = 43;

fn location_get(vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    Ok(location_obj(vm))
}

fn location_put(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    // [PutForwards=href]
    let v = string(vm, &arg(vm, ctx, 0))?;
    navigate(vm, &v, false)?;
    Ok(Value::Undefined)
}

fn current_url() -> Option<url::Url> {
    url::Url::parse(&super::page_url()).ok()
}

/// Location-object navigate: a fragment-only change stays in the document (hashchange); anything else
/// is staged for the shell, which performs navigations.
fn navigate(vm: &mut Vm, target: &str, replace: bool) -> JsResult<()> {
    let base = super::page_url();
    let resolved = match url::Url::parse(&base).and_then(|b| b.join(target)) {
        Ok(u) => u,
        Err(_) => match url::Url::parse(target) {
            Ok(u) => u,
            Err(_) => return throw_dom(vm, "SyntaxError", &format!("'{target}' is not a valid URL.")),
        },
    };
    if let Some(cur) = current_url() {
        let mut a = cur.clone();
        a.set_fragment(None);
        let mut b = resolved.clone();
        b.set_fragment(None);
        if a == b && resolved.fragment().is_some() {
            let old = cur.to_string();
            let new = resolved.to_string();
            if old != new {
                // AETHERWPT3 (SR138): "navigate to a fragment" step 1 — the navigate event (HTML §7.2.6.10); an
                // intercepted one is the URL and history update steps alone (no `hashchange`).
                match navigation::begin(vm, &new, if replace { "replace" } else { "push" }, true) {
                    navigation::Begin::Cancel => return Ok(()),
                    navigation::Begin::Intercept => {
                        url_update(vm, &new, replace);
                        navigation::commit(vm);
                        return Ok(());
                    }
                    navigation::Begin::Proceed => {}
                }
                page(|p| p.url = new.clone());
                super::Engine::set_doc_url(&new);
                // A fragment navigation is a same-document session history entry (HTML §7.4.2.3.3
                // "navigate to a fragment": historyHandling push, or replace for location.replace).
                history::queue(if replace {
                    history::Op::Replace { url: new.clone(), state: None }
                } else {
                    history::Op::Push { url: new.clone(), state: None }
                });
                let init = vm.new_plain_object();
                vm.create_data_property(init, PropertyKey::from_str("oldURL"), s(&old))?;
                vm.create_data_property(init, PropertyKey::from_str("newURL"), s(&new))?;
                let fp = vm.intr().function_proto;
                let f = vm.make_native_with("", 0, fire_hashchange, false, Some(fp), vec![Value::Object(init)]);
                let r = root(vm, Value::Object(f));
                page(|p| p.tasks.push_back(super::Task::Callback(r)));
                navigation::commit(vm);
            }
            return Ok(());
        }
    }
    // AETHERWPT3 (SR138): a cross-document navigation's navigate event (HTML §7.2.6.10, "fire a push/replace/reload
    // navigate event", isSameDocument false): canceled, intercepted (a same-document navigation after all), or
    // staged for the shell. A `javascript:` URL fires none.
    if resolved.scheme() != "javascript" {
        let href = resolved.to_string();
        let ty = if replace || href == super::page_url() { "replace" } else { "push" };
        match navigation::begin(vm, &href, ty, false) {
            navigation::Begin::Cancel => return Ok(()),
            navigation::Begin::Intercept => {
                url_update(vm, &href, ty == "replace");
                navigation::commit(vm);
                return Ok(());
            }
            navigation::Begin::Proceed => {}
        }
    }
    super::stage_navigation(resolved.to_string(), None);
    crate::ledger::record_dom("location-navigation-staged");
    Ok(())
}

/// AETHERWPT3 (SR138): an intercepted navigation's "URL and history update steps" (HTML §7.4.4): the document's URL
/// and a new (or the replaced) session history entry whose classic history state is null — no fetch, no
/// `hashchange`.
fn url_update(vm: &mut Vm, url: &str, replace: bool) {
    page(|p| p.url = url.to_string());
    super::Engine::set_doc_url(url);
    if let Value::Object(h) = history_obj(vm) {
        set_slot(vm, h, 0, Value::Null);
    }
    history::queue(if replace {
        history::Op::Replace { url: url.to_string(), state: None }
    } else {
        history::Op::Push { url: url.to_string(), state: None }
    });
}

/// Following a hyperlink from a script-dispatched click (fragment links stay in the document).
pub(crate) fn navigate_from_link(vm: &mut Vm, href: &str) -> JsResult<()> {
    navigate(vm, href, false)
}

/// `window.event` ([Replaceable]): the current event while a listener runs.
fn window_event_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let realm = frames::realm_of_window(vm, &ctx.this);
    Ok(super::events::current_event(realm))
}

fn window_event_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let v = arg(vm, ctx, 0);
    let g = vm.realm().global;
    vm.heap.get_mut(g).props.insert(PropertyKey::from_str("event"), Prop::data(v, WEC));
    Ok(Value::Undefined)
}

fn fire_hashchange(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let init = vm.native_slot(ctx.callee, 0).as_object();
    let e = super::events::new_event(vm, "HashChangeEvent", "hashchange", true, false, init);
    super::events::dispatch(vm, e, TargetKey::Window);
    Ok(Value::Undefined)
}

fn loc_part_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let part = callee_str(vm, ctx);
    let Some(u) = current_url() else { return Ok(s(if part == "href" { "about:blank" } else { "" })) };
    Ok(s(&super::html::url_part(&u, &part)))
}

fn loc_part_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let part = callee_str(vm, ctx);
    let v = string(vm, &arg(vm, ctx, 0))?;
    if part == "href" {
        navigate(vm, &v, false)?;
        return Ok(Value::Undefined);
    }
    let Some(mut u) = current_url() else { return Ok(Value::Undefined) };
    super::html::set_url_part(&mut u, &part, &v);
    navigate(vm, &u.href(), false)?;
    Ok(Value::Undefined)
}

fn loc_assign(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    need(vm, ctx, 1, "Location", "assign")?;
    let v = string(vm, &arg(vm, ctx, 0))?;
    navigate(vm, &v, false)?;
    Ok(Value::Undefined)
}

fn loc_replace(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    need(vm, ctx, 1, "Location", "replace")?;
    let v = string(vm, &arg(vm, ctx, 0))?;
    navigate(vm, &v, true)?;
    Ok(Value::Undefined)
}

fn loc_reload(vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    let u = super::page_url();
    // AETHERWPT3 (SR138): the reload navigate event (HTML §7.2.6.10); an intercepted reload stays in the document.
    match navigation::begin(vm, &u, "reload", false) {
        navigation::Begin::Cancel => return Ok(Value::Undefined),
        navigation::Begin::Intercept => {
            navigation::commit(vm);
            return Ok(Value::Undefined);
        }
        navigation::Begin::Proceed => {}
    }
    super::stage_navigation(u, None);
    Ok(Value::Undefined)
}

// =================================================================================================
// History (HTML §7.7.2) — over the tab's session history (`history.rs`)
// =================================================================================================

/// The document's History object; a fresh one starts from the current entry's state.
fn history_obj(vm: &mut Vm) -> Value {
    let doc = dom::main_doc();
    dom::cached(vm, doc, SO_HISTORY, |vm| {
        let state = history::current_state();
        let state = history::parse_state(vm, state.as_deref());
        let p = iface("History").unwrap().proto;
        host_obj(vm, p, T_HISTORY, vec![state, num(1.0)])
    })
}

fn history_get(vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    Ok(history_obj(vm))
}

fn this_history(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Obj> {
    match this_tagged(vm, &ctx.this, T_HISTORY) {
        Some(o) => Ok(o),
        None => vm.throw_type("Illegal invocation"),
    }
}

fn history_length(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    this_history(vm, ctx)?;
    Ok(num(history::length() as f64))
}

fn history_state(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let o = this_history(vm, ctx)?;
    Ok(slot(vm, o, 0))
}

fn history_push(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let o = this_history(vm, ctx)?;
    let which = callee_str(vm, ctx);
    let state = arg(vm, ctx, 0);
    // StructuredSerializeForStorage, approximated by a JSON round trip.
    let json = vm.realm().intrinsics.json;
    let stringify = vm.get(json, &PropertyKey::from_str("stringify"))?;
    let parse = vm.get(json, &PropertyKey::from_str("parse"))?;
    let text = vm.call(&stringify, &Value::Object(json), &[state])?;
    let serialized = if text.is_undefined() { None } else { Some(string(vm, &text)?) };
    let cloned = if text.is_undefined() { Value::Null } else { vm.call(&parse, &Value::Object(json), &[text])? };
    let mut entry_url = super::page_url();
    let mut new_url = None;
    let u = arg(vm, ctx, 2);
    if !u.is_nullish() {
        let u = string(vm, &u)?;
        let base = super::page_url();
        if let Ok(nu) = url::Url::parse(&base).and_then(|b| b.join(&u)) {
            let same_origin = current_url().is_some_and(|c| c.same_origin(&nu));
            if !same_origin {
                return throw_dom(vm, "SecurityError", "A history state object with URL cannot be created in a document with a different origin.");
            }
            entry_url = nu.href();
            new_url = Some(nu);
        }
    }
    // AETHERWPT3 (SR138): "shared history push/replace state steps" step 8 — the navigate event (HTML §7.2.6.10,
    // isSameDocument true); a canceled one leaves the URL and state as they were.
    let ty = if which == "pushState" { "push" } else { "replace" };
    if navigation::begin(vm, &entry_url, ty, true) == navigation::Begin::Cancel {
        return Ok(Value::Undefined);
    }
    set_slot(vm, o, 0, cloned);
    if let Some(nu) = new_url {
        page(|p| p.url = nu.to_string());
        super::Engine::set_doc_url(&nu.href());
    }
    // The session history entry (AETHERCHROME): pushState adds one, replaceState rewrites the current.
    history::queue(if which == "pushState" {
        history::Op::Push { url: entry_url, state: serialized }
    } else {
        history::Op::Replace { url: entry_url, state: serialized }
    });
    navigation::commit(vm);
    Ok(Value::Undefined)
}

/// `back()`, `forward()`, `go(delta)`: traverse the session history (queued — §7.7.2 "traverse the
/// history by a delta" runs as a task; the engine applies it at its next drain). `go(0)` / `go()` is
/// a reload.
fn history_nav(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    this_history(vm, ctx)?;
    let which = callee_str(vm, ctx);
    let delta = match which.as_str() {
        "back" => -1,
        "forward" => 1,
        _ => {
            let d = arg(vm, ctx, 0);
            if d.is_undefined() { 0 } else { vm.to_int32(&d)? }
        }
    };
    if delta == 0 {
        let u = super::page_url();
        super::stage_navigation(u, None);
    } else {
        history::queue(history::Op::Go(delta));
    }
    Ok(Value::Undefined)
}

fn history_scroll_restoration(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let o = this_history(vm, ctx)?; // AETHERCORSPLATFORMFIXES (SR1283): the per-document value the setter keeps in slot 2
    Ok(s(if matches!(slot(vm, o, 2), Value::Bool(true)) { "manual" } else { "auto" }))
}

// =================================================================================================
// Navigator, Screen
// =================================================================================================

pub const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36 UnaOS-Aether/0.1.0"; // AETHERAUDITJSSMALLFIXES (SR1263): Chrome's shape, the engine's token last; the ONE string script and every request header send (the Chrome major lives only here)

fn navigator_get(vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    let doc = dom::main_doc();
    Ok(dom::cached(vm, doc, SO_NAVIGATOR, |vm| {
        let p = iface("Navigator").unwrap().proto;
        host_obj(vm, p, T_NAVIGATOR, vec![])
    }))
}

fn nav_str(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let which = callee_str(vm, ctx);
    Ok(s(match which.as_str() {
        "userAgent" => USER_AGENT,
        "appVersion" => &USER_AGENT[8..], // AETHERAUDITJSSMALLFIXES (SR1263): the UA after "Mozilla/", as Chrome
        "appName" => "Netscape",
        "appCodeName" => "Mozilla",
        "platform" => "Linux x86_64", // AETHERAUDITJSSMALLFIXES (SR1263): what the UA's platform token says
        "product" => "Gecko",
        "productSub" => "20030107",
        "vendor" => "Google Inc.", // AETHERAUDITJSSMALLFIXES (SR1263): Chromium's, the vendor a Chrome token implies; `userAgentData` stays undefined (no UA-CH)
        "language" => "en-US",
        _ => "",
    }))
}

fn nav_languages(vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    let a = vm.new_array(vec![s("en-US"), s("en")]);
    Ok(Value::Object(a))
}

fn nav_cores(_vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    Ok(num(std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64))
}

fn nav_send_beacon(vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    let _ = vm;
    crate::ledger::record_js("navigator.sendBeacon-not-sent");
    Ok(Value::Bool(true))
}

fn screen_get(vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    let doc = dom::main_doc();
    Ok(dom::cached(vm, doc, SO_SCREEN, |vm| {
        let p = iface("Screen").unwrap().proto;
        host_obj(vm, p, T_SCREEN, vec![])
    }))
}

fn screen_num(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let which = callee_str(vm, ctx);
    let (w, h) = page(|p| p.viewport);
    Ok(num(match which.as_str() {
        "width" | "availWidth" => w as f64,
        "height" | "availHeight" => h as f64,
        "colorDepth" | "pixelDepth" => 24.0,
        _ => 0.0,
    }))
}

// =================================================================================================
// Document members that belong to the page
// =================================================================================================

fn this_doc(vm: &mut Vm, ctx: &CallCtx) -> JsResult<usize> {
    match dom::node_of(vm, &ctx.this) {
        Some(n) if dom::kind(n) == dom::NK::Document => Ok(n),
        _ => vm.throw_type("Illegal invocation"),
    }
}

fn ready_state(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_doc(vm, ctx)?;
    if d != dom::main_doc() {
        // A nested document reads its context's readiness; any other document is "complete".
        return Ok(s(frames::readiness_of_document(d)));
    }
    Ok(s(page(|p| p.ready_state)))
}

fn current_script_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_doc(vm, ctx)?;
    // A document's own script: a nested one's (AETHERFRAMES runs them with `currentScript` set) is not the page's (SR1741).
    let mine = page(|p| p.current_script).filter(|&el| dom::node_document(el) == d && (d == dom::main_doc() || frames::url_of_document(d).is_some()));
    Ok(dom::wrap_opt(vm, mine))
}

fn default_view(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_doc(vm, ctx)?;
    if d == dom::main_doc() {
        return Ok(Value::Object(vm.realm().global));
    }
    // A nested document's window (AETHERFRAMES); null for a document with no browsing context.
    Ok(frames::window_of_document(vm, d))
}

fn cookie_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_doc(vm, ctx)?; if crate::frame_identity::is_opaque() { return throw_dom(vm, "SecurityError", "The document is sandboxed and lacks the 'allow-same-origin' flag."); } // SR1743
    if d != dom::main_doc() {
        return Ok(s(""));
    }
    crate::ledger::record_dom("document.cookie:get");
    Ok(s(&crate::net::page_cookies(&super::page_url())))
}

fn cookie_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_doc(vm, ctx)?; if crate::frame_identity::is_opaque() { return throw_dom(vm, "SecurityError", "The document is sandboxed and lacks the 'allow-same-origin' flag."); } // SR1743
    let v = string(vm, &arg(vm, ctx, 0))?;
    if d == dom::main_doc() && !v.trim().is_empty() {
        crate::net::page_set_cookie(&super::page_url(), &v);
        crate::ledger::record_dom("document.cookie:set");
    }
    Ok(Value::Undefined)
}

/// The URL of document `d`: the page's for the main document, a nested context's or a created
/// document's own otherwise.
fn doc_url_of(d: usize) -> Option<url::Url> {
    if d == dom::main_doc() {
        return current_url();
    }
    let u = page(|p| p.docs.get(&d).map(|m| m.url.clone())).unwrap_or_else(super::page_url);
    url::Url::parse(&u).ok()
}

fn doc_str(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_doc(vm, ctx)?;
    let which = callee_str(vm, ctx);
    Ok(s(&match which.as_str() {
        "referrer" => String::new(),
        "domain" => doc_url_of(d).map(|u| u.hostname()).unwrap_or_default(),
        "visibilityState" => if super::visibility::is_hidden(d) { "hidden" } else { "visible" }.into(), // SR1947
        "designMode" => "off".into(),
        "lastModified" => {
            let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let days = secs / 86400;
            let (y, m, dd) = civil(days as i64);
            let t = secs % 86400;
            format!("{:02}/{:02}/{:04} {:02}:{:02}:{:02}", m, dd, y, t / 3600, (t / 60) % 60, t % 60)
        }
        _ => String::new(),
    }))
}

/// `document.domain = v` (HTML §7.5.2) — refused. A document with no host (opaque origin, sandboxed)
/// throws "SecurityError"; so does a value that is neither the host nor a dot-boundary suffix of it.
/// A permitted value changes nothing: Aether's agent clusters are origin-keyed (Chromium's default
/// since 2022), where the setter does not relax the same-origin check.
fn doc_domain_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_doc(vm, ctx)?;
    let v = string(vm, &arg(vm, ctx, 0))?.to_ascii_lowercase();
    let host = doc_url_of(d).map(|u| u.hostname().to_ascii_lowercase()).unwrap_or_default(); // the host without its port (AETHERSUITE, SR131)
    let sandboxed = crate::frames::by_document(d).and_then(crate::frames::get).is_some_and(|c| c.origin.starts_with("null"));
    if host.is_empty() || sandboxed {
        return throw_dom(vm, "SecurityError", "Failed to set the 'domain' property on 'Document': Assignment is forbidden for sandboxed iframes.");
    }
    let suffix = v == host || (!v.is_empty() && v.contains('.') && host.ends_with(&format!(".{v}")) && host.parse::<std::net::IpAddr>().is_err());
    if !suffix {
        return throw_dom(vm, "SecurityError", &format!("Failed to set the 'domain' property on 'Document': '{v}' is not a suffix of '{host}'."));
    }
    crate::ledger::record_dom("document.domain-setter-no-effect");
    Ok(Value::Undefined)
}

/// Days since 1970-01-01 → (year, month, day) (proleptic Gregorian).
fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn doc_hidden(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_doc(vm, ctx)?;
    Ok(Value::Bool(super::visibility::is_hidden(d)))
}

fn doc_has_focus(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_doc(vm, ctx)?;
    Ok(Value::Bool(frames::has_focus(d)))
}

fn active_element(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_doc(vm, ctx)?;
    if d != dom::main_doc() && frames::url_of_document(d).is_none() {
        return Ok(Value::Null);
    }
    // AETHER-FRAME-LEAK (SR1741): each document names an element of its own: the focused one, or the frame it is inside.
    let f = page(|p| p.focused).filter(|&f| dom::is_connected(f)).and_then(|f| frames::seen_from(d, f));
    let f = f.or_else(|| dom::body_of(d)).or_else(|| dom::document_element_of(d));
    Ok(dom::wrap_opt(vm, f))
}

fn doc_location(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_doc(vm, ctx)?;
    if d != dom::main_doc() {
        return Ok(frames::location_of_document(vm, d));
    }
    Ok(location_obj(vm))
}

fn doc_location_put(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    this_doc(vm, ctx)?;
    location_put(vm, ctx)
}

fn doc_dir_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_doc(vm, ctx)?;
    let v = dom::document_element_of(d).and_then(|h| dom::attr_value(h, "dir")).unwrap_or_default().to_ascii_lowercase();
    Ok(s(if matches!(v.as_str(), "ltr" | "rtl" | "auto") { &v } else { "" }))
}

fn doc_dir_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_doc(vm, ctx)?;
    let v = string(vm, &arg(vm, ctx, 0))?;
    if let Some(h) = dom::document_element_of(d) {
        dom::set_attr(vm, h, "dir", &v);
    }
    Ok(Value::Undefined)
}

fn scrolling_element(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_doc(vm, ctx)?;
    let e = dom::document_element_of(d);
    Ok(dom::wrap_opt(vm, e))
}

fn doc_write(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_doc(vm, ctx)?;
    let mut text = String::new();
    for i in 0..ctx.argc {
        text.push_str(&string(vm, &arg(vm, ctx, i))?);
    }
    if callee_str(vm, ctx) == "writeln" {
        text.push('\n');
    }
    super::loader::document_write(vm, d, &text)?;
    Ok(Value::Undefined)
}

fn doc_open(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_doc(vm, ctx)?;
    super::loader::document_open(vm, d)?;
    Ok(Value::Object(ctx.this.as_object().unwrap()))
}

fn doc_close(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_doc(vm, ctx)?;
    super::loader::document_close(vm, d)?;
    Ok(Value::Undefined)
}

// =================================================================================================
// WindowProperties (named access on the Window, HTML §7.2.4)
// =================================================================================================

thread_local! {
    static NAMED_HANDLER: std::cell::Cell<Option<Obj>> = const { std::cell::Cell::new(None) };
}

/// The element `window[name]` names: the first element with that id, or an `embed`/`form`/`img`/
/// `object` with that name.
fn named_element(name: &str) -> Option<usize> {
    named_element_in(dom::main_doc(), name)
}

/// [`named_element`] over document `doc` (a nested context's window names its own document's elements).
fn named_element_in(doc: usize, name: &str) -> Option<usize> {
    if name.is_empty() {
        return None;
    }
    with_doc(|d| {
        d.query_first(html_core::NodeId(doc), |d, i| {
            d.element(i).is_some_and(|e| {
                e.attr("id") == Some(name)
                    || (e.ns == html_core::Namespace::Html
                        && matches!(e.local.as_str(), "embed" | "form" | "img" | "object")
                        && e.attr("name") == Some(name))
            })
        })
        .map(|i| i.0)
    })
}

fn wp_name(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Option<String>> {
    let k = vm.arg(ctx, 1);
    let key = vm.to_property_key(&k)?;
    Ok(match key {
        PropertyKey::Str(s) => Some(s.to_rust()),
        _ => None,
    })
}

fn wp_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let t = vm.arg(ctx, 0).as_object().unwrap();
    let kv = vm.arg(ctx, 1);
    let key = vm.to_property_key(&kv)?;
    let recv = vm.arg(ctx, 2);
    if vm.has_property(t, &key)? {
        return vm.get_with_receiver(t, &key, &recv);
    }
    // AETHERFRAMES: the receiver is the top window or a nested one; its child navigables come first
    // (`window[0]`, `window["frameName"]`), then its document's named elements.
    let owner = recv.as_object().and_then(frames::ctx_of_global).unwrap_or(crate::frames::TOP);
    if let Some(w) = frames::named_or_indexed(vm, owner, &key) {
        return Ok(w);
    }
    if let Some(n) = wp_name(vm, ctx)? {
        if let Some(el) = named_element_in(frames::document_of(owner), &n) {
            return Ok(wrap(vm, el));
        }
    }
    Ok(Value::Undefined)
}

fn wp_has(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let t = vm.arg(ctx, 0).as_object().unwrap();
    let kv = vm.arg(ctx, 1);
    let key = vm.to_property_key(&kv)?;
    if vm.has_property(t, &key)? {
        return Ok(Value::Bool(true));
    }
    if frames::named_or_indexed(vm, crate::frames::TOP, &key).is_some() {
        return Ok(Value::Bool(true));
    }
    Ok(Value::Bool(wp_name(vm, ctx)?.and_then(|n| named_element(&n)).is_some()))
}

fn wp_gopd(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let t = vm.arg(ctx, 0).as_object().unwrap();
    let kv = vm.arg(ctx, 1);
    let key = vm.to_property_key(&kv)?;
    if let Some(d) = vm.get_own_property(t, &key)? {
        return Ok(vm.from_property_descriptor(&d));
    }
    let frame = frames::named_or_indexed(vm, crate::frames::TOP, &key);
    let named = match frame {
        Some(w) => Some(w),
        None => wp_name(vm, ctx)?.and_then(|n| named_element(&n)).map(|el| wrap(vm, el)),
    };
    if let Some(v) = named {
        let o = vm.new_plain_object();
        vm.create_data_property(o, PropertyKey::from_str("value"), v)?;
        vm.create_data_property(o, PropertyKey::from_str("writable"), Value::Bool(true))?;
        vm.create_data_property(o, PropertyKey::from_str("enumerable"), Value::Bool(false))?;
        vm.create_data_property(o, PropertyKey::from_str("configurable"), Value::Bool(true))?;
        return Ok(Value::Object(o));
    }
    Ok(Value::Undefined)
}

fn wp_define(vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    let _ = vm;
    Ok(Value::Bool(false))
}

fn wp_delete(_vm: &mut Vm, _ctx: &CallCtx) -> JsResult<Value> {
    Ok(Value::Bool(false))
}

// =================================================================================================
// Installation
// =================================================================================================

fn global_accessor(vm: &mut Vm, name: &str, get: NativeFn, set: Option<NativeFn>, data: Option<&str>, unforgeable: bool) {
    let g = vm.realm().global;
    let fp = vm.intr().function_proto;
    let slots = data.map(|d| vec![s(d)]).unwrap_or_default();
    let gf = vm.make_native_with(&format!("get {name}"), 0, get, false, Some(fp), slots.clone());
    let sf = set.map(|f| vm.make_native_with(&format!("set {name}"), 1, f, false, Some(fp), slots));
    let flags = if unforgeable { E } else { E | C };
    vm.heap.get_mut(g).props.insert(PropertyKey::from_str(name), Prop { slot: Slot::Accessor(Some(gf), sf), flags });
}

fn global_op(vm: &mut Vm, name: &str, len: u32, f: NativeFn, data: Option<&str>) {
    let g = vm.realm().global;
    let fp = vm.intr().function_proto;
    let slots = data.map(|d| vec![s(d)]).unwrap_or_default();
    let fo = vm.make_native_with(name, len, f, false, Some(fp), slots);
    vm.heap.get_mut(g).props.insert(PropertyKey::from_str(name), Prop::data(Value::Object(fo), WEC));
}

/// [Replaceable] attributes (`self`, `innerWidth`, …): a setter that defines an own data property.
fn replaceable_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let name = callee_str(vm, ctx);
    let v = arg(vm, ctx, 0);
    let g = vm.realm().global;
    vm.heap.get_mut(g).props.insert(PropertyKey::from_str(&name), Prop::data(v, WEC));
    Ok(Value::Undefined)
}

pub fn install(vm: &mut Vm) {
    let et = iface("EventTarget").unwrap();
    // WindowProperties: a proxy (named access) between Window.prototype and EventTarget.prototype.
    let target = vm.new_object(Some(et.proto));
    let handler = vm.new_plain_object();
    for (name, f, len) in [
        ("get", wp_get as NativeFn, 3),
        ("has", wp_has, 2),
        ("getOwnPropertyDescriptor", wp_gopd, 2),
        ("defineProperty", wp_define, 3),
        ("deleteProperty", wp_delete, 2),
    ] {
        let fo = vm.make_native(name, len, f, false);
        vm.heap.get_mut(handler).props.insert(PropertyKey::from_str(name), Prop::data(Value::Object(fo), WEC));
    }
    let wp = vm.alloc(ObjectData::new(
        None,
        Kind::Proxy(Some(Box::new(ProxyData { target, handler, callable: false, ctor: false, revoked: false }))),
    ));
    root(vm, Value::Object(wp));
    NAMED_HANDLER.with(|h| h.set(Some(handler)));
    let window = interface(vm, "Window", Some(et), None);
    vm.heap.get_mut(window.proto).proto = Some(wp);
    register_iface("Window", window);
    let g = vm.realm().global;
    vm.heap.get_mut(g).proto = Some(window.proto);
    attr(vm, window.proto, "event", window_event_get, Some(window_event_set));

    // [LegacyUnforgeable] window, document, location, top.
    global_accessor(vm, "window", global_self, None, None, true);
    global_accessor(vm, "document", global_document, None, None, true);
    global_accessor(vm, "location", location_get, Some(location_put), None, true);
    global_accessor(vm, "top", frames::windows::global_top, None, None, true);
    for name in ["self", "frames", "parent"] {
        global_accessor(vm, name, if name == "parent" { frames::windows::global_parent } else { global_self }, Some(replaceable_set), Some(name), false);
    }
    for name in ["innerWidth", "innerHeight", "outerWidth", "outerHeight", "scrollX", "scrollY", "pageXOffset", "pageYOffset", "devicePixelRatio", "screenX", "screenY", "screenLeft", "screenTop"] {
        global_accessor(vm, name, global_number, Some(replaceable_set), Some(name), false);
    }
    global_accessor(vm, "length", global_frames_length, Some(replaceable_set), Some("length"), false);
    global_accessor(vm, "opener", global_null, Some(replaceable_set), Some("opener"), false);
    global_accessor(vm, "frameElement", global_null, None, None, false);
    global_accessor(vm, "closed", global_false, None, None, false);
    global_accessor(vm, "isSecureContext", global_true, None, None, false);
    global_accessor(vm, "origin", global_origin, Some(replaceable_set), Some("origin"), false);
    global_accessor(vm, "history", history_get, None, None, false);
    global_accessor(vm, "navigator", navigator_get, None, None, false);
    global_accessor(vm, "screen", screen_get, Some(replaceable_set), Some("screen"), false);
    data(vm, g, "name", s(&crate::frame_identity::name()), WEC);
    data(vm, g, "status", s(""), WEC);

    global_op(vm, "setTimeout", 1, set_timeout, None);
    global_op(vm, "setInterval", 1, set_interval, None);
    global_op(vm, "clearTimeout", 0, clear_timer, None);
    global_op(vm, "clearInterval", 0, clear_timer, None);
    global_op(vm, "requestAnimationFrame", 1, request_animation_frame, None);
    global_op(vm, "cancelAnimationFrame", 1, cancel_animation_frame, None);
    global_op(vm, "queueMicrotask", 1, queue_microtask, None);
    global_op(vm, "getComputedStyle", 1, super::cssom::get_computed_style, None);
    global_op(vm, "matchMedia", 1, match_media, None);
    global_op(vm, "btoa", 1, btoa, None);
    global_op(vm, "atob", 1, atob, None);
    global_op(vm, "reportError", 1, report_error, None);
    global_op(vm, "postMessage", 1, post_message, None);
    // `getSelection` is the Selection API's (js/selection.rs installs it on the global): the old stub that
    // shadowed it returned an object with no `collapse`/`modify` (AETHERWPT3 fold, SR138).
    for name in ["alert", "confirm", "prompt", "print", "stop", "focus", "blur", "close"] {
        global_op(vm, name, 0, if name == "focus" { frames::top_focus } else { dialog_stub }, Some(name));
    }
    // AETHERWPT3 (SR138): the window open steps (HTML §7.2.2.1), auxiliary contexts in js/frames.rs.
    global_op(vm, "open", 0, window_open, None);
    for name in ["scroll", "scrollTo", "scrollBy"] {
        global_op(vm, name, 0, window_scroll, Some(name));
    }
    super::events::install_handlers(vm, g, super::events::GLOBAL_HANDLERS);
    super::events::install_handlers(vm, g, super::events::WINDOW_HANDLERS);

    // console
    let op_ = vm.intr().object_proto;
    // AETHERWPT2 (SR135): a WebIDL namespace object's [[Prototype]] is an empty object whose [[Prototype]] is
    // %Object.prototype% (WebIDL §3.13, console-is-a-namespace).
    let ns_proto = vm.new_object(Some(op_));
    let console = vm.new_object(Some(ns_proto));
    let fp = vm.intr().function_proto;
    for name in ["log", "info", "warn", "error", "debug", "trace", "dir", "dirxml", "table", "group", "groupCollapsed", "groupEnd", "time", "timeEnd", "timeLog", "count", "countReset"] {
        let f = vm.make_native_with(name, 0, console_method, false, Some(fp), vec![s(name)]);
        vm.heap.get_mut(console).props.insert(PropertyKey::from_str(name), Prop::data(Value::Object(f), WEC));
    }
    let f = vm.make_native("assert", 0, console_assert, false);
    vm.heap.get_mut(console).props.insert(PropertyKey::from_str("assert"), Prop::data(Value::Object(f), WEC));
    for name in ["clear", "profile", "profileEnd", "timeStamp"] {
        let f = vm.make_native(name, 0, console_noop, false);
        vm.heap.get_mut(console).props.insert(PropertyKey::from_str(name), Prop::data(Value::Object(f), WEC));
    }
    let tag = PropertyKey::Sym(vm.wk.to_string_tag.clone());
    vm.heap.get_mut(console).props.insert(tag, Prop::data(s("console"), C));
    data(vm, g, "console", Value::Object(console), WC);

    // performance
    let perf_i = interface(vm, "Performance", Some(et), None);
    register_iface("Performance", perf_i);
    op(vm, perf_i.proto, "now", 0, performance_now);
    attr(vm, perf_i.proto, "timeOrigin", performance_time_origin, None);
    // The Performance object is an EventTarget (HR-TIME): a platform target with its own serial.
    let perf_id = page(|p| {
        p.target_serial += 1;
        p.target_serial
    });
    let perf = idl::host_obj(vm, perf_i.proto, idl::T_ETARGET, vec![num(perf_id as f64)]);
    let perf_root = root(vm, Value::Object(perf));
    page(|p| p.other_targets.insert(perf_id, (perf, perf_root)));
    data(vm, g, "performance", Value::Object(perf), WEC);

    // MediaQueryList
    let mql = interface(vm, "MediaQueryList", Some(et), None);
    register_iface("MediaQueryList", mql);
    attr(vm, mql.proto, "matches", mql_matches, None);
    attr(vm, mql.proto, "media", mql_media, None);
    idl::op_with(vm, mql.proto, "addListener", 1, mql_listener, s("addEventListener"));
    idl::op_with(vm, mql.proto, "removeListener", 1, mql_listener, s("removeEventListener")); mql_install_events(vm, mql.proto); // AETHERAUDITJSSMALLFIXES (SR1263): onchange and MediaQueryListEvent

    // Location
    let loc = interface(vm, "Location", None, None);
    register_iface("Location", loc);
    for part in ["href", "origin", "protocol", "host", "hostname", "port", "pathname", "search", "hash"] {
        let setter = if part == "origin" { None } else { Some(loc_part_set as NativeFn) };
        attr_with(vm, loc.proto, part, loc_part_get, setter, s(part));
    }
    op(vm, loc.proto, "assign", 1, loc_assign);
    op(vm, loc.proto, "replace", 1, loc_replace);
    op(vm, loc.proto, "reload", 0, loc_reload);
    let ts = vm.make_native_with("toString", 0, loc_part_get, false, Some(fp), vec![s("href")]);
    vm.heap.get_mut(loc.proto).props.insert(PropertyKey::from_str("toString"), Prop::data(Value::Object(ts), WEC));

    // History
    let hist = interface(vm, "History", None, None);
    register_iface("History", hist);
    attr(vm, hist.proto, "length", history_length, None);
    attr(vm, hist.proto, "state", history_state, None);
    attr(vm, hist.proto, "scrollRestoration", history_scroll_restoration, Some(history_scroll_restoration_set)); // AETHERCORSPLATFORMFIXES (SR1283): settable enum
    idl::op_with(vm, hist.proto, "pushState", 2, history_push, s("pushState"));
    idl::op_with(vm, hist.proto, "replaceState", 2, history_push, s("replaceState"));
    for name in ["back", "forward", "go"] {
        idl::op_with(vm, hist.proto, name, 0, history_nav, s(name));
    }

    // Navigator, Screen
    let nav = interface(vm, "Navigator", None, None);
    register_iface("Navigator", nav);
    for name in ["userAgent", "appVersion", "appName", "appCodeName", "platform", "product", "productSub", "vendor", "language"] {
        attr_with(vm, nav.proto, name, nav_str, None, s(name));
    }
    attr(vm, nav.proto, "languages", nav_languages, None);
    attr(vm, nav.proto, "hardwareConcurrency", nav_cores, None);
    attr(vm, nav.proto, "onLine", global_true, None);
    attr(vm, nav.proto, "cookieEnabled", global_true, None);
    attr(vm, nav.proto, "webdriver", global_false, None);
    attr(vm, nav.proto, "pdfViewerEnabled", global_false, None);
    attr(vm, nav.proto, "maxTouchPoints", global_zero, None);
    attr(vm, nav.proto, "doNotTrack", global_null, None);
    op(vm, nav.proto, "javaEnabled", 0, global_false);
    op(vm, nav.proto, "sendBeacon", 1, nav_send_beacon); install_platform_denials(vm); // AETHERCORSPLATFORMFIXES (SR1283): permissions / Notification / geolocation, present and honestly denied
    let scr = interface(vm, "Screen", None, None);
    register_iface("Screen", scr);
    for name in ["width", "height", "availWidth", "availHeight", "colorDepth", "pixelDepth"] {
        attr_with(vm, scr.proto, name, screen_num, None, s(name));
    }

    // Document members that are the page's.
    let dp = iface("Document").unwrap().proto;
    attr(vm, dp, "readyState", ready_state, None);
    attr(vm, dp, "currentScript", current_script_get, None);
    attr(vm, dp, "defaultView", default_view, None);
    attr(vm, dp, "cookie", cookie_get, Some(cookie_set));
    for name in ["referrer", "lastModified", "visibilityState", "designMode"] {
        attr_with(vm, dp, name, doc_str, None, s(name));
    }
    attr_with(vm, dp, "domain", doc_str, Some(doc_domain_set), s("domain"));
    attr(vm, dp, "hidden", doc_hidden, None);
    op(vm, dp, "hasFocus", 0, doc_has_focus);
    op(vm, dp, "execCommand", 1, exec_command); op(vm, dp, "queryCommandSupported", 1, query_command_supported); op(vm, dp, "queryCommandEnabled", 1, query_command_enabled); // AETHERCONTENTEDITABLEBLOB (SR1271)
    attr(vm, dp, "activeElement", active_element, None);
    attr(vm, dp, "location", doc_location, Some(doc_location_put));
    attr(vm, dp, "dir", doc_dir_get, Some(doc_dir_set));
    attr(vm, dp, "scrollingElement", scrolling_element, None);
    attr(vm, dp, "fullscreenElement", global_null, None);
    attr(vm, dp, "pointerLockElement", global_null, None);
    idl::op_with(vm, dp, "write", 0, doc_write, s("write"));
    idl::op_with(vm, dp, "writeln", 0, doc_write, s("writeln"));
    op(vm, dp, "open", 0, doc_open);
    op(vm, dp, "close", 0, doc_close);
    op(vm, dp, "createEvent", 1, super::events::create_event);
    // document.getSelection: js/selection.rs installs the Selection API's on the Document prototype
    super::events::install_handlers(vm, dp, super::events::GLOBAL_HANDLERS);
    super::events::install_handlers(vm, dp, &["readystatechange", "visibilitychange", "DOMContentLoaded"]);

    // `__ledger(name)`: lets the JS preludes record their own honest gaps in the page's ledger.
    global_op(vm, "__ledger", 1, ledger_native, None);
    let lk = PropertyKey::from_str("__ledger");
    if let Some(p) = vm.heap.get_mut(g).props.get_mut(&lk) {
        p.flags = WC;
    }

    // The platform preludes: URL/URLSearchParams, TextEncoder/Decoder, AbortController, DOMParser,
    // crypto, fetch/XMLHttpRequest, storage, MessageChannel, the observer stubs, structuredClone.
    crate::api::fetch::init(vm);
    crate::api::platform::init(vm);
    // AETHERWPT2 (SR135): marks, measures and a delivering PerformanceObserver (after COMPAT's stub).
    super::timeline::install(vm);
    install_font_face_set(vm); // AETHERFONTFACESETREADY (SR1218): `document.fonts`, a minimal FontFaceSet over the @font-face registry

    // AETHERFRAMES (SR83): `contentDocument`/`contentWindow`, the clone and cross-origin helpers, and
    // the top context's record (after the preludes, which the nested realms share).
    frames::install(vm);
}

/// AETHERJS2: installs [`SCHEDULER`]. Runs after `net::install`, whose fetch prelude defines the
/// EventTarget-based AbortSignal (and `__net_handlers`) that TaskSignal extends.
pub fn install_scheduler(vm: &mut Vm) {
    if let Err(e) = vm.run_script_str(SCHEDULER) {
        let m = vm.error_string(&e);
        crate::ledger::record_js(&format!("scheduler-prelude-failed:{}", super::clip(&m, 64)));
    }
}

/// WICG Prioritized Task Scheduling (`scheduler.postTask`, `scheduler.yield`, `TaskController`,
/// `TaskSignal`), as Chromium ships it: three priority queues ("user-blocking" before "user-visible" before
/// "background") drained one task per event-loop task (a 0 ms timer), `yield()` continuations ahead of the
/// tasks of their priority, `delay`, abort through the signal (the promise rejects with its reason), and
/// `setPriority` moving the queued tasks of a TaskController's signal (with a `prioritychange` event).
const SCHEDULER: &str = r#"
(function () {
    var PRIOS = ['user-blocking', 'user-visible', 'background'];
    var queues = { 'user-blocking': [], 'user-visible': [], 'background': [] };
    var conts = { 'user-blocking': [], 'user-visible': [], 'background': [] };
    var prio = new WeakMap();
    var armed = false;
    var hasWork = function () {
        for (var i = 0; i < 3; i++) { if (queues[PRIOS[i]].length || conts[PRIOS[i]].length) { return true; } }
        return false;
    };
    var arm = function () {
        if (!armed && hasWork()) { armed = true; setTimeout(pump, 0); }
    };
    var pump = function () {
        armed = false;
        for (var i = 0; i < 3; i++) {
            var p = PRIOS[i];
            var q = conts[p].length ? conts[p] : queues[p];
            if (q.length) {
                var t = q.shift();
                arm();
                t.run();
                return;
            }
        }
    };
    var checkPrio = function (p, what) {
        if (PRIOS.indexOf(p) < 0) {
            throw new TypeError("Failed to execute '" + what + "': The provided value '" + p + "' is not a valid enum value of type TaskPriority.");
        }
        return p;
    };
    var hide = function (o, name, v) {
        Object.defineProperty(o, name, { value: v, writable: true, configurable: true, enumerable: false });
    };
    function TaskSignal() { throw new TypeError('Illegal constructor'); }
    TaskSignal.prototype = Object.create(AbortSignal.prototype, {
        constructor: { value: TaskSignal, writable: true, configurable: true },
        priority: {
            get: function () { if (!prio.has(this)) { throw new TypeError('Illegal invocation'); } return prio.get(this); },
            configurable: true, enumerable: true,
        },
    });
    Object.defineProperty(TaskSignal.prototype, Symbol.toStringTag, { value: 'TaskSignal', configurable: true });
    __net_handlers(TaskSignal.prototype, ['prioritychange']);
    class TaskController extends AbortController {
        constructor(init) {
            super();
            var p = init && init.priority !== undefined ? checkPrio(String(init.priority), 'TaskController') : 'user-visible';
            var sig = this.signal;
            Object.setPrototypeOf(sig, TaskSignal.prototype);
            prio.set(sig, p);
        }
        setPriority(p) {
            p = checkPrio(String(p), 'setPriority');
            var sig = this.signal, old = prio.get(sig);
            if (p === old) { return; }
            prio.set(sig, p);
            [queues, conts].forEach(function (qs) {
                var moved = qs[old].filter(function (t) { return t.sig === sig && !t.fixed; });
                qs[old] = qs[old].filter(function (t) { return moved.indexOf(t) < 0; });
                moved.forEach(function (t) { t.prio = p; qs[p].push(t); });
            });
            var e = new Event('prioritychange');
            Object.defineProperty(e, 'previousPriority', { value: old, enumerable: true });
            sig.dispatchEvent(e);
        }
    }
    Object.defineProperty(TaskController.prototype, Symbol.toStringTag, { value: 'TaskController', configurable: true });
    var remove = function (t) {
        PRIOS.forEach(function (p) {
            var i = queues[p].indexOf(t);
            if (i >= 0) { queues[p].splice(i, 1); }
        });
    };
    function Scheduler() { throw new TypeError('Illegal constructor'); }
    var scheduler = Object.create(Scheduler.prototype);
    hide(Scheduler.prototype, 'postTask', function postTask(callback, options) {
        if (typeof callback !== 'function') {
            throw new TypeError("Failed to execute 'postTask' on 'Scheduler': parameter 1 is not of type 'SchedulerPostTaskCallback'.");
        }
        options = options || {};
        var signal = options.signal;
        var fixed = options.priority !== undefined;
        var p = fixed ? checkPrio(String(options.priority), 'postTask') : (signal && prio.has(signal) ? prio.get(signal) : 'user-visible');
        var delay = Math.max(0, Number(options.delay) || 0);
        return new Promise(function (resolve, reject) {
            if (signal && signal.aborted) { reject(signal.reason); return; }
            var t = { sig: signal, fixed: fixed, prio: p, done: false };
            t.run = function () {
                if (t.done) { return; }
                t.done = true;
                try { resolve(callback()); } catch (e) { reject(e); }
            };
            if (signal) {
                signal.addEventListener('abort', function () {
                    if (t.done) { return; }
                    t.done = true;
                    remove(t);
                    reject(signal.reason);
                });
            }
            var enqueue = function () { if (!t.done) { queues[t.prio].push(t); arm(); } };
            if (delay > 0) { setTimeout(enqueue, delay); } else { enqueue(); }
        });
    });
    hide(Scheduler.prototype, 'yield', function () {
        return new Promise(function (resolve) {
            conts['user-visible'].push({ run: function () { resolve(); } });
            arm();
        });
    });
    Object.defineProperty(Scheduler.prototype, Symbol.toStringTag, { value: 'Scheduler', configurable: true });
    hide(globalThis, 'Scheduler', Scheduler);
    hide(globalThis, 'TaskSignal', TaskSignal);
    hide(globalThis, 'TaskController', TaskController);
    Object.defineProperty(globalThis, 'scheduler', { value: scheduler, writable: true, configurable: true, enumerable: true });
})();
"#;

// ---- AETHERFONTFACESETREADY (LEDGER SR1218): `document.fonts`, a minimal FontFaceSet over the @font-face registry (named tail block) ----

/// AETHERFONTFACESETREADY (SR1218): the page's `same_object` slot holding `ready`'s resolver until the settle hook queues it.
const SO_FONTS_READY: u8 = 44;

/// AETHERFONTFACESETREADY (SR1218): the settle hook (`fonts::webfont::apply_rules`, VM-free): font loads are synchronous at
/// the cascade, so once one has run every face the document can get is registered; `ready`'s resolver runs as the next task
/// (both drivers run tasks). A no-op once taken, or with no page armed.
pub fn fontfaceset_settle() {
    if crate::fonts::webfont::net_pending() || crate::fonts::webfont::lazy_holds() { return; } page(|p| if let Some((_, r)) = p.same_object.remove(&(usize::MAX, SO_FONTS_READY)) { p.tasks.push_back(super::Task::Callback(r)) }); // AETHERFONTFACENETSOURCE (SR1235): `ready` waits while a script font fetch is in flight; its drain settles it; AETHERFONTFACELAZYLOAD (SR1253): and while a needed face waits for its re-check or the cap
}

/// AETHERFONTFACESETREADY (SR1218): `__fonts(op, a)`: "arm" roots `ready`'s resolver; "faces" the registered faces; "check"
/// the matcher's answer for a font shorthand; "match" the registered faces `fonts::stack` selects (null when `a` does not parse).
fn fonts_native(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let op = { let v = arg(vm, ctx, 0); vm.to_string(&v)?.to_rust() };
    if op == "arm" {
        if let Value::Object(o) = arg(vm, ctx, 1) { let r = idl::root(vm, Value::Object(o)); page(|p| p.same_object.insert((usize::MAX, SO_FONTS_READY), (o, r))); }
        return Ok(Value::Undefined);
    }
    if op == "face-fetch" || op == "face-wait" { return fontface_net_native(vm, ctx, &op); } if op.starts_with("face-") { return fontface_native(vm, ctx, &op); } if op == "faces" { return Ok(s(&crate::fonts::webfont::faces_json())); } // AETHERFONTFACECONSTRUCTOR (SR1225): the FontFace ops (face-n / face-probe / face-set / face-reset)
    let a = { let v = arg(vm, ctx, 1); vm.to_string(&v)?.to_rust() };
    let Some(sel) = crate::canvas::text::parse_font(&a).map(|f| f.sel(None)) else { return Ok(Value::Null) };
    Ok(if op == "check" { Value::Bool(crate::fonts::face(&sel).is_some()) } else { s(&crate::fonts::webfont::matched_json(&crate::fonts::stack(&sel))) })
}

fn install_font_face_set(vm: &mut Vm) {
    global_op(vm, "__fonts", 2, fonts_native, None);
    let g = vm.realm().global;
    if let Some(p) = vm.heap.get_mut(g).props.get_mut(&PropertyKey::from_str("__fonts")) { p.flags = WC; }
    if let Err(e) = vm.run_script_str(FONT_FACE_SET).and_then(|_| vm.run_script_str(FONT_FACE_CTOR)).and_then(|_| vm.run_script_str(FONT_FACE_NET)) { // AETHERFONTFACECONSTRUCTOR (SR1225): `new FontFace`, add / delete / clear and the load events, after the set
        let m = vm.error_string(&e);
        crate::ledger::record_js(&format!("fontfaceset-prelude-failed:{}", super::clip(&m, 64)));
    }
}

/// AETHERFONTFACESETREADY (SR1218): css-font-loading-3 FontFaceSet, minimal: `ready` resolves with the set at the task after
/// the first cascade (the resolver the hook queues), `status`, `check` / `load` through layout's font stack, and iteration
/// over the registered faces as frozen records (empty while loading: the registry may still hold the last document's).
const FONT_FACE_SET: &str = r#"
(function () {
    var F = __fonts, TOKEN = {}, loaded = false, res, cache = [null, []];
    var bad = function (m, font) { return new DOMException("Failed to execute '" + m + "' on 'FontFaceSet': Could not resolve '" + font + "' as a font.", 'SyntaxError'); };
    var faces = function () {
        if (!loaded) { return (F.added || []).slice(); } // AETHERFONTFACECONSTRUCTOR (SR1225): the FontFaces a script added are members while loading too
        var j = F('faces');
        if (j !== cache[0]) { cache = [j, JSON.parse(j).map(function (d) { return Object.freeze({ family: d[0], style: d[1], weight: d[2], status: 'loaded' }); })]; }
        return cache[1].slice(0, Math.max(0, cache[1].length - F('face-n'))).concat(F.added || []); // AETHERFONTFACECONSTRUCTOR (SR1225): the script faces are listed as their FontFace objects, in set order
    };
    class FontFaceSet extends EventTarget {
        constructor(tok) { if (tok !== TOKEN) { throw new TypeError('Illegal constructor'); } super(); }
        get ready() { return ready; }
        get status() { return loaded ? 'loaded' : 'loading'; }
        get size() { return faces().length; }
        check(font, text) { var r = F('check', String(font)); if (r === null) { throw bad('check', font); } return r; }
        load(font, text) {
            var r = F('match', String(font));
            if (r === null) { return Promise.reject(bad('load', font)); }
            var all = faces();
            return Promise.resolve(JSON.parse(r).map(function (i) { return F.pick ? F.pick(all, i) : all[i]; }).filter(function (f) { return f !== undefined; }));
        }
        forEach(cb, thisArg) { var set = this; faces().slice().forEach(function (f) { cb.call(thisArg, f, f, set); }); }
        has(f) { return faces().indexOf(f) >= 0; }
        values() { return faces().slice()[Symbol.iterator](); }
        entries() { return faces().map(function (f) { return [f, f]; })[Symbol.iterator](); }
    }
    FontFaceSet.prototype.keys = FontFaceSet.prototype.values;
    FontFaceSet.prototype[Symbol.iterator] = FontFaceSet.prototype.values;
    Object.defineProperty(FontFaceSet.prototype, Symbol.toStringTag, { value: 'FontFaceSet', configurable: true });
    var set = new FontFaceSet(TOKEN);
    var ready = new Promise(function (r) { res = r; });
    F('arm', function () { loaded = true; res(set); });
    Object.defineProperty(globalThis, 'FontFaceSet', { value: FontFaceSet, writable: true, configurable: true, enumerable: false });
    Object.defineProperty(Document.prototype, 'fonts', { get: function () { return set; }, configurable: true, enumerable: true });
})();
"#;

// ---- AETHERFONTFACECONSTRUCTOR (LEDGER SR1225): `new FontFace`, `document.fonts.add` / `delete` / `clear` and the load events, over the one @font-face registration fn (named tail block) ----

/// AETHERFONTFACECONSTRUCTOR (SR1225): `__fonts('face-…', a)`: "face-n" how many script faces are registered; "face-probe"
/// whether the one composed rule `a` registers (1) or not (0); "face-set" the loaded faces the set holds (`a`: a JSON array
/// of rules, set order) register now and the page lays out again; "face-reset" a new document drops the last one's. Each
/// goes through `fonts::webfont::script_faces` (the ONE registration fn, `apply_rules`) with `ready`'s resolver held out of
/// the page so a script-time registration never settles `ready` before the document's cascade.
fn fontface_native(vm: &mut Vm, ctx: &CallCtx, op: &str) -> JsResult<Value> {
    let a = { let v = arg(vm, ctx, 1); if matches!(v, Value::Undefined) { String::new() } else { vm.to_string(&v)?.to_rust() } };
    let css: Vec<String> = match op {
        "face-set" => serde_json::from_str(&a).unwrap_or_default(),
        "face-probe" => vec![a],
        _ => Vec::new(),
    };
    let held = page(|p| p.same_object.remove(&(usize::MAX, SO_FONTS_READY)));
    let n = crate::fonts::webfont::script_faces(op.trim_start_matches("face-"), &css);
    if let Some(h) = held { page(|p| p.same_object.insert((usize::MAX, SO_FONTS_READY), h)); }
    if op == "face-set" { super::touch(); }
    Ok(Value::Number(n as f64))
}

/// AETHERFONTFACECONSTRUCTOR (SR1225): css-font-loading-3 `FontFace` (§2) and the FontFaceSet's `add` / `delete` / `clear`
/// and `loading` / `loadingdone` / `loadingerror` (§3). A face is ONE `@font-face` rule text the registry parses, so its
/// descriptors mean what a rule's mean; a string source is the rule's `src` (`url()` / `local()`), an ArrayBuffer or view
/// becomes a `data:` URL (the same decode road) and loads at construction (Blink's rule). Text that could leave the rule
/// (a brace anywhere, a quote / backslash / control in the family, a `;` in a descriptor or outside the source's `url()`)
/// is refused: status "error", SyntaxError.
const FONT_FACE_CTOR: &str = r#"
(function () {
    var F = __fonts, K = Symbol('FontFace'), KE = Symbol('fontfaces'), added = [], pending = 0, done = [], failed = [];
    F('face-reset');
    var syntax = function (m) { return new DOMException("Failed to construct 'FontFace': " + m, 'SyntaxError'); };
    var familyOk = function (v) { return !/["\\{}\u0000-\u001f\u007f]/.test(v); };
    var descOk = function (v) { return !/[{};"\\\u0000-\u001f\u007f]/.test(v); };
    var srcOk = function (v) { return !/[{}]/.test(v) && !/[;\\\u0000-\u001f]/.test(v.replace(/url\([^)]*\)/gi, '').replace(/"[^"\\]*"|'[^'\\]*'/g, '')); };
    var DESC = { style: 'normal', weight: 'normal', stretch: 'normal', unicodeRange: 'U+0-10FFFF', featureSettings: 'normal', variationSettings: 'normal', display: 'auto', ascentOverride: 'normal', descentOverride: 'normal', lineGapOverride: 'normal' };
    var isLoaded = function (f) { return f[K].status === 'loaded'; };
    var rule = function (r) { return '@font-face{font-family:"' + r.family + '";src:' + r.src + ';font-style:' + r.style + ';font-weight:' + r.weight + ';font-stretch:' + r.stretch + ';unicode-range:' + r.unicodeRange + '}'; };
    var sync = function () { F('face-set', JSON.stringify(added.filter(isLoaded).map(function (f) { return rule(f[K]); }))); };
    var fire = function (type, list) { var s = document.fonts; if (s) { s.dispatchEvent(new FontFaceSetLoadEvent(type, { fontfaces: list })); } };
    var started = function (face) {
        if (added.indexOf(face) < 0 || face[K].counted) { return; }
        face[K].counted = true;
        if (pending++ === 0) { Promise.resolve().then(function () { fire('loading', [face]); }); }
    };
    var settled = function (face) {
        if (added.indexOf(face) >= 0 && isLoaded(face)) { sync(); }
        if (!face[K].counted) { return; }
        face[K].counted = false;
        (isLoaded(face) ? done : failed).push(face);
        if (--pending === 0) {
            var d = done, f = failed;
            done = []; failed = [];
            Promise.resolve().then(function () { fire('loadingdone', d); if (f.length) { fire('loadingerror', f); } });
        }
    };
    var finish = function (face, ok) {
        var r = face[K];
        r.status = ok ? 'loaded' : 'error';
        if (ok) { r.ok(face); } else { r.no(new DOMException('A network error occurred.', 'NetworkError')); }
        settled(face);
    };
    class FontFace {
        constructor(family, source, descriptors) {
            var d = descriptors || {}, r = this[K] = { family: String(family), status: 'unloaded', src: null, counted: false }, ok = familyOk(r.family);
            Object.keys(DESC).forEach(function (k) { r[k] = d[k] === undefined ? DESC[k] : String(d[k]); if (!descOk(r[k])) { ok = false; } });
            r.loaded = new Promise(function (y, n) { r.ok = y; r.no = n; });
            r.loaded.catch(function () {});
            var bytes = source instanceof ArrayBuffer ? new Uint8Array(source) : (ArrayBuffer.isView(source) ? new Uint8Array(source.buffer, source.byteOffset, source.byteLength) : null);
            if (bytes) {
                var bin = '';
                for (var i = 0; i < bytes.length; i += 8192) { bin += String.fromCharCode.apply(null, Array.from(bytes.subarray(i, i + 8192))); }
                r.src = 'url(data:font/sfnt;base64,' + btoa(bin) + ')';
            } else {
                r.src = String(source);
                if (!srcOk(r.src)) { ok = false; }
            }
            if (!ok) { r.status = 'error'; r.no(syntax('the family, a descriptor or the source could not be parsed.')); return; }
            if (bytes) { r.status = 'loading'; finish(this, F('face-probe', rule(r)) === 1); }
        }
        get status() { return this[K].status; }
        get loaded() { return this[K].loaded; }
        get family() { return this[K].family; }
        set family(v) { v = String(v); if (!familyOk(v)) { throw syntax("'" + v + "' is not a valid family name."); } this[K].family = v; if (added.indexOf(this) >= 0 && isLoaded(this)) { sync(); } }
        load() {
            var face = this, r = this[K];
            if (r.status === 'unloaded') {
                r.status = 'loading';
                started(face);
                Promise.resolve().then(function () { F.net(function () { return rule(r); }, function (ok) { finish(face, ok); }); });
            }
            return r.loaded;
        }
    }
    Object.keys(DESC).forEach(function (k) {
        Object.defineProperty(FontFace.prototype, k, {
            get: function () { return this[K][k]; },
            set: function (v) { v = String(v); if (!descOk(v)) { throw syntax("'" + v + "' is not a valid value for '" + k + "'."); } this[K][k] = v; if (added.indexOf(this) >= 0 && isLoaded(this)) { sync(); } },
            configurable: true, enumerable: true
        });
    });
    Object.defineProperty(FontFace.prototype, Symbol.toStringTag, { value: 'FontFace', configurable: true });
    class FontFaceSetLoadEvent extends Event {
        constructor(type, init) { super(type, init); this[KE] = Object.freeze(init && init.fontfaces ? Array.from(init.fontfaces) : []); }
        get fontfaces() { return this[KE]; }
    }
    Object.defineProperty(FontFaceSetLoadEvent.prototype, Symbol.toStringTag, { value: 'FontFaceSetLoadEvent', configurable: true });
    var P = FontFaceSet.prototype;
    P.add = function (face) {
        if (!(face instanceof FontFace)) { throw new TypeError("Failed to execute 'add' on 'FontFaceSet': parameter 1 is not of type 'FontFace'."); }
        if (added.indexOf(face) < 0) {
            added.push(face);
            if (face[K].status === 'loading') { started(face); }
            if (isLoaded(face)) { sync(); }
        }
        return this;
    };
    P.delete = function (face) {
        var i = added.indexOf(face);
        if (i < 0) { return false; }
        added.splice(i, 1);
        if (isLoaded(face)) { sync(); }
        return true;
    };
    P.clear = function () {
        if (!added.length) { return; }
        var any = added.some(isLoaded);
        added.length = 0;
        if (any) { sync(); }
    };
    ['loading', 'loadingdone', 'loadingerror'].forEach(function (t) {
        var k = Symbol(t);
        Object.defineProperty(P, 'on' + t, {
            get: function () { return this[k] || null; },
            set: function (h) { if (this[k]) { this.removeEventListener(t, this[k]); } this[k] = typeof h === 'function' ? h : null; if (this[k]) { this.addEventListener(t, this[k]); } },
            configurable: true, enumerable: true
        });
    });
    F.added = added;
    F.pick = function (all, i) { var css = all.length - added.length; return i < css ? all[i] : added.filter(isLoaded)[i - css]; };
    Object.defineProperty(globalThis, 'FontFace', { value: FontFace, writable: true, configurable: true, enumerable: false });
    Object.defineProperty(globalThis, 'FontFaceSetLoadEvent', { value: FontFaceSetLoadEvent, writable: true, configurable: true, enumerable: false });
})();
"#;

// ---- AETHERFONTFACENETSOURCE (LEDGER SR1235): a script FontFace's http(s) source stays loading until the off-thread font fetch settles, then re-probes through the one registration (named tail block) ----

/// AETHERFONTFACENETSOURCE (SR1235): the page's `same_object` slot holding the prelude's ONE wake fn while a face waits.
const SO_FONT_NET: u8 = 45;

/// AETHERFONTFACENETSOURCE (SR1235): `__fonts('face-fetch', rule)`: whether the rule's http(s) source is in flight after asking
/// (`fonts::webfont::net_fetch`; 0 = stored, failed or none); `__fonts('face-wait', fn)`: roots the wake fn (once) until the
/// tick's drain queues it.
fn fontface_net_native(vm: &mut Vm, ctx: &CallCtx, op: &str) -> JsResult<Value> {
    if op == "face-wait" {
        if let Value::Object(o) = arg(vm, ctx, 1) {
            if !page(|p| p.same_object.contains_key(&(usize::MAX, SO_FONT_NET))) { let r = idl::root(vm, Value::Object(o)); page(|p| p.same_object.insert((usize::MAX, SO_FONT_NET), (o, r))); }
        }
        return Ok(Value::Undefined);
    }
    let a = { let v = arg(vm, ctx, 1); vm.to_string(&v)?.to_rust() };
    Ok(Value::Number(crate::fonts::webfont::net_fetch(&a) as f64))
}

/// AETHERFONTFACENETSOURCE (SR1235): the drain's hook (`fonts::webfont::take_net_settled`, VM-free, the engine tick): the wake
/// fn runs as the next task (each waiting face re-probes); with no fetch left in flight `ready`'s held settle follows it.
pub fn fontface_net_settled(left: bool) {
    page(|p| if let Some((_, r)) = p.same_object.remove(&(usize::MAX, SO_FONT_NET)) { p.tasks.push_back(super::Task::Callback(r)) });
    if !left { fontfaceset_settle(); }
}

/// AETHERFONTFACENETSOURCE (SR1235): `F.net(css, done)`, load()'s probe: a source that registers now (data:, file:, a buffer,
/// bytes the loader prefetched) answers at once as SR1225 did, with no fetch; else an http(s) source in flight waits for the
/// wake and probes again (stored -> loaded; failed, 404, bad data -> error, NetworkError); else it fails.
const FONT_FACE_NET: &str = r#"
(function () {
    var F = __fonts, waiting = [];
    var wake = function () { var w = waiting; waiting = []; w.forEach(function (f) { f(); }); };
    F.net = function (css, done) {
        if (F('face-probe', css()) === 1) { done(true); return; }
        if (F('face-fetch', css()) > 0) { waiting.push(function () { F.net(css, done); }); F('face-wait', wake); return; }
        done(false);
    };
})();
"#;

// ---- AETHERIMGDENSITYDPR (LEDGER SR1242): the device pixel ratio read outside script (named tail block) ----

/// AETHERIMGDENSITYDPR (SR1242): the ratio `devicePixelRatio` reports (the tab's zoom, [`set_device_pixel_ratio`]), for a
/// non-script reader (`images::selection_environment`); the same cell, no second store.
pub fn device_pixel_ratio() -> f64 {
    DPR.with(|d| d.get())
}

// ---- AETHERCONTENTEDITABLEBLOB (LEDGER SR1271): the editing host's edits at the document caret (beforeinput, the DOM change, input) and document.execCommand (named tail block) ----

/// AETHERCONTENTEDITABLEBLOB (SR1271): one edit of an editing host's content at the caret (typed text, Backspace, Delete, Enter
/// and the execCommand editing commands all run [`host_edit`]).
#[derive(Clone, Copy)]
pub(crate) enum HostEdit<'a> {
    Text(&'a str),
    /// The person's paste: text like any other but for the events' `inputType` (SR1890).
    Paste(&'a str),
    Backward,
    Forward,
    LineBreak,
}

/// AETHERCONTENTEDITABLEBLOB (SR1271): a planned DOM change: splice a Text node (node, offset, removed, inserted), a new Text node
/// in (parent, before), a `<br>` in (parent, before) after an optional split of (Text, offset), or a removed node.
enum CePlan {
    Splice(usize, u32, u32, String),
    NewText(usize, Option<usize>, String),
    Br(usize, Option<usize>, Option<(usize, u32)>),
    Remove(usize),
}

fn ce_text(n: usize) -> Option<String> {
    (dom::kind(n) == dom::NK::Text).then(|| with_doc(|d| dom::char_data(d, n)))
}

fn ce_u16(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

fn ce_sib(n: usize, next: bool) -> Option<usize> {
    with_doc(|d| (if next { d.next_sibling(html_core::NodeId(n)) } else { d.prev_sibling(html_core::NodeId(n)) }).map(|x| x.0))
}

fn ce_index(n: usize) -> u32 {
    dom::parent_of(n).map_or(0, |p| dom::children_of(p).iter().position(|&c| c == n).unwrap_or(0) as u32)
}

pub(super) fn ce_host_of(n: usize) -> Option<(usize, bool)> {
    crate::dom::a11y::focus::editing_host_of(&dom::node_ref(n)).map(|(h, p)| (h.id().0, p))
}

/// The UTF-16 offset of the grapheme boundary (UAX #29, font_core) before (`back`) or after `off` in `s`; None at the edge.
fn ce_grapheme(s: &str, off: u32, back: bool) -> Option<u32> {
    let b = font_core::grapheme::clusters(s).into_iter().map(|(a, _)| ce_u16(&s[..a])).chain(std::iter::once(ce_u16(s)));
    if back { b.filter(|&x| x < off).last() } else { b.into_iter().find(|&x| x > off) }
}

/// One grapheme off the near end of the neighbour `k` (a Text node), or `k` itself when it is a `<br>`.
fn ce_delete_in(k: Option<usize>, back: bool) -> Option<CePlan> {
    let k = k?;
    if let Some(t) = ce_text(k) {
        let len = ce_u16(&t);
        let g = ce_grapheme(&t, if back { len } else { 0 }, back)?;
        return Some(if back { CePlan::Splice(k, g, len - g, String::new()) } else { CePlan::Splice(k, 0, g, String::new()) });
    }
    with_doc(|d| d.element(html_core::NodeId(k)).is_some_and(|e| e.is_html("br"))).then_some(CePlan::Remove(k))
}

/// The plan of `edit` at `host`'s caret: the selection's focus when it is in `host`'s editable content (a non-collapsed selection
/// collapses to it), else the end of `host`. An element point uses its adjacent Text child. None: nothing to do.
fn ce_plan(host: usize, plain: bool, edit: HostEdit<'_>) -> Option<CePlan> {
    let (n, off) = match crate::selection::get().map(|s| s.focus) {
        Some(p) if ce_host_of(p.node).is_some_and(|(h, _)| h == host) => (p.node, p.offset),
        _ => (host, dom::children_of(host).len() as u32),
    };
    let (ep, ei) = if ce_text(n).is_some() { (dom::parent_of(n)?, ce_index(n) as usize) } else { (n, off as usize) };
    let kids = dom::children_of(ep);
    let ei = ei.min(kids.len());
    let tpos = if ce_text(n).is_some() { Some((n, off)) } else {
        ei.checked_sub(1).and_then(|k| kids.get(k).copied()).and_then(|k| ce_text(k).map(|t| (k, ce_u16(&t)))).or_else(|| kids.get(ei).copied().filter(|&k| ce_text(k).is_some()).map(|k| (k, 0)))
    };
    let tlen = tpos.map_or(0, |(t, _)| ce_u16(&ce_text(t).unwrap_or_default()));
    let edit = match edit { HostEdit::LineBreak if plain => HostEdit::Text("\n"), e => e };
    match (edit, tpos) {
        (HostEdit::Text(s) | HostEdit::Paste(s), _) if s.replace('\r', "").is_empty() => None,
        (HostEdit::Text(s) | HostEdit::Paste(s), Some((t, o))) => Some(CePlan::Splice(t, o, 0, s.replace('\r', ""))),
        (HostEdit::Text(s) | HostEdit::Paste(s), None) => Some(CePlan::NewText(ep, kids.get(ei).copied(), s.replace('\r', ""))),
        (HostEdit::LineBreak, Some((t, 0))) => Some(CePlan::Br(dom::parent_of(t)?, Some(t), None)),
        (HostEdit::LineBreak, Some((t, o))) if o >= tlen => Some(CePlan::Br(dom::parent_of(t)?, ce_sib(t, true), None)),
        (HostEdit::LineBreak, Some((t, o))) => Some(CePlan::Br(dom::parent_of(t)?, None, Some((t, o)))),
        (HostEdit::LineBreak, None) => Some(CePlan::Br(ep, kids.get(ei).copied(), None)),
        (HostEdit::Backward, Some((t, o))) if o > 0 => ce_grapheme(&ce_text(t)?, o, true).map(|g| CePlan::Splice(t, g, o - g, String::new())),
        (HostEdit::Backward, Some((t, _))) => ce_delete_in(ce_sib(t, false), true),
        (HostEdit::Backward, None) => ce_delete_in(ei.checked_sub(1).and_then(|k| kids.get(k).copied()), true),
        (HostEdit::Forward, Some((t, o))) if o < tlen => ce_grapheme(&ce_text(t)?, o, false).map(|g| CePlan::Splice(t, o, g - o, String::new())),
        (HostEdit::Forward, Some((t, _))) => ce_delete_in(ce_sib(t, true), false),
        (HostEdit::Forward, None) => ce_delete_in(kids.get(ei).copied(), false),
    }
}

/// Runs `plan` through the DOM's own mutators (MutationObserver records, live ranges, restyle); answers the caret after it.
fn ce_apply(vm: &mut Vm, plan: CePlan) -> (usize, u32) {
    match plan {
        CePlan::Splice(t, off, del, ins) => {
            let _ = dom::replace_data(vm, t, off, del, &ins);
            (t, off + ce_u16(&ins))
        }
        CePlan::NewText(p, before, s) => {
            let t = dom::create_text(dom::node_document(p), s.clone());
            dom::insert(vm, t, p, before);
            (t, ce_u16(&s))
        }
        CePlan::Br(p, mut before, split) => {
            if let Some((t, off)) = split {
                let u: Vec<u16> = ce_text(t).unwrap_or_default().encode_utf16().collect();
                let tail = String::from_utf16_lossy(u.get(off as usize..).unwrap_or(&[]));
                let _ = dom::replace_data(vm, t, off, u32::MAX, "");
                let nt = dom::create_text(dom::node_document(p), tail);
                dom::insert(vm, nt, p, ce_sib(t, true));
                before = Some(nt);
            }
            let br = dom::create_element(dom::node_document(p), html_core::Namespace::Html, "br");
            dom::insert(vm, br, p, before);
            (p, ce_index(br) + 1)
        }
        CePlan::Remove(k) => {
            let (p, i) = (dom::parent_of(k).unwrap_or(k), ce_index(k));
            dom::remove(vm, k);
            (p, i)
        }
    }
}

/// A trusted InputEvent (`beforeinput` cancelable, `input` not; both bubble) at `host`; false when a listener canceled it.
fn ce_input_event(vm: &mut Vm, host: usize, ty: &str, input_type: &str, data: Option<&str>) -> bool {
    let init = vm.new_plain_object();
    let ri = root(vm, Value::Object(init));
    let _ = vm.create_data_property(init, PropertyKey::from_str("inputType"), s(input_type));
    let _ = vm.create_data_property(init, PropertyKey::from_str("data"), data.map_or(Value::Null, s));
    let e = super::events::new_event(vm, "InputEvent", ty, true, ty == "beforeinput", Some(init));
    let r = root(vm, Value::Object(e));
    let (ok, _) = super::events::dispatch(vm, e, TargetKey::Node(host));
    unroot(vm, r);
    unroot(vm, ri);
    ok
}

/// AETHERCONTENTEDITABLEBLOB (SR1271): `edit` at editing host `host`'s caret (Input Events: a `user` edit fires `beforeinput`, whose
/// cancel blocks it; execCommand fires none, as browsers), the DOM change, the collapsed caret after it, then `input` with its
/// `inputType` and `data`. False when there was nothing to do (no events).
pub(crate) fn host_edit(vm: &mut Vm, host: usize, plain: bool, edit: HostEdit<'_>, user: bool) -> bool {
    if ce_plan(host, plain, edit).is_none() {
        return false;
    }
    let (it, data) = match edit {
        HostEdit::Text(t) => ("insertText", Some(t)),
        HostEdit::Paste(t) => ("insertFromPaste", Some(t)),
        HostEdit::LineBreak => ("insertLineBreak", None),
        HostEdit::Backward => ("deleteContentBackward", None),
        HostEdit::Forward => ("deleteContentForward", None),
    };
    if user && !ce_input_event(vm, host, "beforeinput", it, data) {
        return true;
    }
    let Some(plan) = ce_plan(host, plain, edit) else { return true }; // a beforeinput listener may have moved the caret or the text
    let (node, offset) = ce_apply(vm, plan);
    crate::selection::set(Some(crate::selection::Selection::collapsed(crate::selection::Point { node, offset })));
    ce_input_event(vm, host, "input", it, data);
    true
}

/// The commands [`exec_command`] performs (lowercase).
const CE_COMMANDS: [&str; 7] = ["copy", "inserttext", "delete", "forwarddelete", "insertlinebreak", "insertparagraph", "selectall"];

fn ce_focused_host(d: usize) -> Option<(usize, bool)> {
    page(|p| p.focused).filter(|&f| dom::root_document(f) == d).and_then(ce_host_of)
}

/// AETHERCONTENTEDITABLEBLOB (SR1271): `document.execCommand(command, showUI, value)` on the focused editing host through the keys'
/// [`host_edit`]: insertText, delete, forwardDelete, insertLineBreak, insertParagraph (performed as the line break; its new block
/// is owed) and selectAll (the host's, else the body's, contents). Any other command answers false and is ledgered.
fn exec_command(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let name = string(vm, &arg(vm, ctx, 0))?;
    let cmd = name.to_ascii_lowercase();
    let value = match arg(vm, ctx, 2) { Value::Undefined => String::new(), v => string(vm, &v)? };
    let d = this_doc(vm, ctx)?;
    let host = ce_focused_host(d); // SR1741: a document's command edits that document
    let edit = match cmd.as_str() {
        "copy" => return Ok(Value::Bool(super::copy_command::run(vm, d))), "inserttext" => HostEdit::Text(&value),
        "delete" => HostEdit::Backward,
        "forwarddelete" => HostEdit::Forward,
        "insertlinebreak" | "insertparagraph" => HostEdit::LineBreak,
        "selectall" => {
            let Some(r) = host.map(|h| h.0).or_else(|| dom::body_of(d)) else { return Ok(Value::Bool(false)) };
            let end = crate::selection::Point { node: r, offset: dom::children_of(r).len() as u32 };
            crate::selection::set(Some(crate::selection::Selection { anchor: crate::selection::Point { node: r, offset: 0 }, focus: end }));
            return Ok(Value::Bool(true));
        }
        _ => {
            crate::ledger::record_dom(&format!("execCommand:{name}"));
            return Ok(Value::Bool(false));
        }
    };
    Ok(Value::Bool(host.is_some_and(|(h, plain)| host_edit(vm, h, plain, edit, false))))
}

fn query_command_supported(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let cmd = string(vm, &arg(vm, ctx, 0))?.to_ascii_lowercase();
    Ok(Value::Bool(CE_COMMANDS.contains(&cmd.as_str())))
}

fn query_command_enabled(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let d = this_doc(vm, ctx)?;
    let cmd = string(vm, &arg(vm, ctx, 0))?.to_ascii_lowercase();
    if cmd == "copy" { return Ok(Value::Bool(super::copy_command::enabled(d))); } Ok(Value::Bool(CE_COMMANDS.contains(&cmd.as_str()) && (cmd == "selectall" || ce_focused_host(d).is_some())))
}

// ---- AETHERAUDITJSSMALLFIXES (LEDGER SR1263): MediaQueryList is a platform EventTarget whose `change` fires on a flip (named tail block) ----

/// AETHERAUDITJSSMALLFIXES (SR1263): a MediaQueryList for `q`: the platform-EventTarget shape (slot 0 the target serial, as
/// the Performance object and `new EventTarget()`), slot 1 the query, slot 2 its last result; rooted in the page's
/// `other_targets`, which IS the live-list registry (per engine, cleared with the page state per document).
fn mql_new(vm: &mut Vm, proto: Obj, q: &str) -> Obj {
    let id = page(|p| {
        p.target_serial += 1;
        p.target_serial
    });
    let now = media_matches(q);
    let o = host_obj(vm, proto, T_ETARGET, vec![num(id as f64), s(q), Value::Bool(now)]);
    let r = root(vm, Value::Object(o));
    page(|p| p.other_targets.insert(id, (o, r)));
    o
}

/// AETHERAUDITJSSMALLFIXES (SR1263): `this` as a MediaQueryList (a platform EventTarget whose prototype is MediaQueryList's).
fn this_mql(vm: &Vm, this: &Value) -> Option<Obj> {
    let o = this_tagged(vm, this, T_ETARGET)?;
    (vm.heap.get(o).proto == iface("MediaQueryList").map(|i| i.proto)).then_some(o)
}

/// AETHERAUDITJSSMALLFIXES (SR1263): `onchange` on MediaQueryList and the MediaQueryListEvent interface (`matches` / `media`
/// read from the event's init; no constructor yet: AETHER-MQL-EVENT-CTOR).
fn mql_install_events(vm: &mut Vm, mql_proto: Obj) {
    super::events::install_handlers(vm, mql_proto, &["change"]);
    let ev = interface(vm, "MediaQueryListEvent", iface("Event"), None);
    register_iface("MediaQueryListEvent", ev);
    for m in ["matches", "media"] {
        attr_with(vm, ev.proto, m, mqle_member, None, s(m));
    }
}

fn mqle_member(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let Some(e) = this_tagged(vm, &ctx.this, T_EVENT) else { return vm.throw_type("Illegal invocation") };
    let name = callee_str(vm, ctx);
    match slot(vm, e, 6) {
        Value::Object(init) => idl::get(vm, init, &name),
        _ => Ok(Value::Undefined),
    }
}

/// AETHERAUDITJSSMALLFIXES (SR1263): CSSOM View "evaluate media queries and report changes", called from the engine's ONE
/// environment-change place (the Resize arm: a window resize and a zoom both arrive there) after the page viewport took
/// the new size: every live list whose result flipped queues ONE `change` task (run before the next frame's rAF); a list
/// that did not flip gets nothing. Nothing runs per frame.
pub fn media_environment_changed(vm: &mut Vm) {
    let Some(proto) = iface("MediaQueryList").map(|i| i.proto) else { return };
    let mut lists: Vec<(u32, Obj)> = page(|p| p.other_targets.iter().map(|(id, (o, _))| (*id, *o)).collect());
    lists.sort_by_key(|l| l.0);
    for (id, o) in lists {
        if vm.heap.get(o).proto != Some(proto) {
            continue;
        }
        let q = match slot(vm, o, 1) {
            Value::String(q) => q.to_rust(),
            _ => continue,
        };
        let now = media_matches(&q);
        if matches!(slot(vm, o, 2), Value::Bool(was) if was == now) {
            continue;
        }
        set_slot(vm, o, 2, Value::Bool(now));
        let Ok(media) = idl::get(vm, o, "media") else { continue };
        let init = vm.new_plain_object();
        vm.heap.get_mut(init).props.insert(PropertyKey::from_str("matches"), Prop::data(Value::Bool(now), WEC));
        vm.heap.get_mut(init).props.insert(PropertyKey::from_str("media"), Prop::data(media, WEC));
        let fp = vm.intr().function_proto;
        let f = vm.make_native_with("", 0, fire_mql_change, false, Some(fp), vec![num(id as f64), Value::Object(init)]);
        let r = root(vm, Value::Object(f));
        page(|p| p.tasks.push_back(super::Task::Callback(r)));
    }
}

fn fire_mql_change(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = match vm.native_slot(ctx.callee, 0) {
        Value::Number(n) => n as u32,
        _ => return Ok(Value::Undefined),
    };
    let init = vm.native_slot(ctx.callee, 1).as_object();
    let e = super::events::new_event(vm, "MediaQueryListEvent", "change", false, false, init);
    super::events::dispatch(vm, e, TargetKey::Other(id));
    Ok(Value::Undefined)
}

// ---- AETHERCORSPLATFORMFIXES (LEDGER SR1283): permissions / Notification / geolocation denials and the scrollRestoration setter (named tail block) ----

/// AETHERCORSPLATFORMFIXES (SR1283): `history.scrollRestoration` set (HTML §7.7.2, a WebIDL enum: `auto` | `manual`, any
/// other value ignored), kept per document on its History object (slot 2, read by `history_scroll_restoration`). The engine
/// restores no scroll on traversal yet (AETHER-SCROLL-RESTORATION), so `manual` changes nothing else today.
fn history_scroll_restoration_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let o = this_history(vm, ctx)?;
    let v = arg(vm, ctx, 0);
    let v = vm.to_string(&v)?.to_rust();
    if v == "auto" || v == "manual" {
        set_slot(vm, o, 2, Value::Bool(v == "manual"));
    }
    Ok(Value::Undefined)
}

/// AETHERCORSPLATFORMFIXES (SR1283): installs [`PLATFORM_DENIALS`] (from the Navigator install, after EventTarget).
fn install_platform_denials(vm: &mut Vm) {
    if let Err(e) = vm.run_script_str(PLATFORM_DENIALS) {
        let m = vm.error_string(&e);
        crate::ledger::record_js(&format!("platform-denials-prelude-failed:{}", super::clip(&m, 64)));
    }
}

/// AETHERCORSPLATFORMFIXES (SR1283): presence with honest denial, so feature detection and startup code do not throw.
/// Permissions §5 `navigator.permissions.query({name})` resolves a PermissionStatus (an EventTarget: `name`, `state`,
/// `onchange`): `denied` for the powers nothing grants (no prompt exists), `granted` for writing the clipboard (js/clipboard.rs
/// writes and reads under transient activation), never `prompt`; an unknown or missing name rejects TypeError.
/// Notifications §2 `Notification`: `permission` `denied`, `maxActions` 0, `requestPermission()` resolves `denied` (and
/// calls the legacy callback); a constructed one shows nothing and fires `error` in a later task. Geolocation §6
/// `navigator.geolocation`: `getCurrentPosition` / `watchPosition` call the error callback in a later task with a
/// GeolocationPositionError `{code: 1 PERMISSION_DENIED}`; `clearWatch` does nothing. One ledger line per API on first use.
const PLATFORM_DENIALS: &str = r#"
(function () {
    var G = globalThis, once = {}, TOKEN = {}, ST = new WeakMap(), watch = 0;
    var gap = function (w) { if (!once[w]) { once[w] = 1; __ledger(w); } };
    var hide = function (o, n, v) { Object.defineProperty(o, n, { value: v, writable: true, configurable: true, enumerable: false }); };
    var later = function (f) { setTimeout(f, 0); };
    var DENIED = ['geolocation', 'notifications', 'push', 'midi', 'camera', 'microphone', 'background-sync', 'persistent-storage', 'screen-wake-lock', 'storage-access', 'clipboard-read'];
    var GRANTED = ['clipboard-write'];
    class PermissionStatus extends EventTarget {
        constructor(t, name, state) {
            if (t !== TOKEN) { throw new TypeError('Illegal constructor'); }
            super();
            ST.set(this, [name, state]);
            this.onchange = null;
        }
        get name() { return ST.get(this)[0]; }
        get state() { return ST.get(this)[1]; }
    }
    class Permissions {
        constructor() { throw new TypeError('Illegal constructor'); }
        query(d) {
            return new Promise(function (res, rej) {
                var n = d && typeof d === 'object' && d.name !== undefined ? String(d.name) : undefined;
                var st = n === 'clipboard-write' && !__clipboard('may') ? 'denied' : GRANTED.indexOf(n) >= 0 ? 'granted' : DENIED.indexOf(n) >= 0 ? 'denied' : null;
                if (st === null) { rej(new TypeError("Failed to execute 'query' on 'Permissions': The provided value '" + n + "' is not a valid enum value of type PermissionName.")); return; }
                gap('permissions-denied-by-engine');
                res(new PermissionStatus(TOKEN, n, st));
            });
        }
    }
    class Notification extends EventTarget {
        constructor(title, options) {
            if (arguments.length < 1) { throw new TypeError("Failed to construct 'Notification': 1 argument required, but only 0 present."); }
            super();
            var o = options || {}, self = this;
            gap('notification-denied-by-engine');
            hide(this, 'title', String(title));
            hide(this, 'body', o.body === undefined ? '' : String(o.body));
            hide(this, 'tag', o.tag === undefined ? '' : String(o.tag));
            hide(this, 'data', o.data === undefined ? null : o.data);
            this.onclick = this.onshow = this.onerror = this.onclose = null;
            later(function () { var e = new Event('error'); self.dispatchEvent(e); if (typeof self.onerror === 'function') { self.onerror.call(self, e); } });
        }
        close() {}
        static get permission() { gap('notification-denied-by-engine'); return 'denied'; }
        static get maxActions() { return 0; }
        static requestPermission(cb) {
            gap('notification-denied-by-engine');
            var p = Promise.resolve('denied');
            if (typeof cb === 'function') { p.then(cb); }
            return p;
        }
    }
    class GeolocationPositionError {
        constructor() { throw new TypeError('Illegal constructor'); }
        get code() { return ST.get(this); }
        get message() { return 'User denied Geolocation'; }
    }
    [GeolocationPositionError, GeolocationPositionError.prototype].forEach(function (o) {
        Object.defineProperties(o, { PERMISSION_DENIED: { value: 1, enumerable: true }, POSITION_UNAVAILABLE: { value: 2, enumerable: true }, TIMEOUT: { value: 3, enumerable: true } });
    });
    var deny = function (ok, err, op) {
        if (typeof ok !== 'function') { throw new TypeError("Failed to execute '" + op + "' on 'Geolocation': parameter 1 is not of type 'Function'."); }
        gap('geolocation-denied-by-engine');
        if (typeof err === 'function') { later(function () { var e = Object.create(GeolocationPositionError.prototype); ST.set(e, 1); err(e); }); }
    };
    class Geolocation {
        constructor() { throw new TypeError('Illegal constructor'); }
        getCurrentPosition(ok, err) { deny(ok, err, 'getCurrentPosition'); }
        watchPosition(ok, err) { deny(ok, err, 'watchPosition'); return ++watch; }
        clearWatch() {}
    }
    var perms = Object.create(Permissions.prototype), geo = Object.create(Geolocation.prototype);
    Object.defineProperty(Navigator.prototype, 'permissions', { get: function () { return perms; }, configurable: true, enumerable: true });
    Object.defineProperty(Navigator.prototype, 'geolocation', { get: function () { return geo; }, configurable: true, enumerable: true });
    [PermissionStatus, Permissions, Notification, Geolocation, GeolocationPositionError].forEach(function (C) { hide(G, C.name, C); });
})();
"#;
