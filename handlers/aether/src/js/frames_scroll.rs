// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-FRAME-SCROLL (LEDGER SR1772): the scrolling members of a frame's window and of its document element. They are the
//! frame's own: the page around it does not move by them.

use super::*;
use crate::frame_scroll::{offset, scroll_to};

/// What `scroll()`, `scrollTo()` and `scrollBy()` were given: `(x, y)` or `{left, top}`; None: that axis stays.
pub fn scroll_args(vm: &mut Vm, ctx: &CallCtx) -> JsResult<(Option<f64>, Option<f64>)> {
    let a = arg(vm, ctx, 0);
    let (mut x, mut y) = (None, None);
    if let Value::Object(o) = &a {
        let l = vm.get(*o, &PropertyKey::from_str("left"))?;
        let t = vm.get(*o, &PropertyKey::from_str("top"))?;
        if !l.is_undefined() {
            x = Some(vm.to_number(&l)?);
        }
        if !t.is_undefined() {
            y = Some(vm.to_number(&t)?);
        }
    } else if ctx.argc >= 2 {
        x = Some(vm.to_number(&a)?);
        y = Some(vm.to_number(&arg(vm, ctx, 1))?);
    }
    Ok((x, y))
}

fn go(id: ContextId, (x, y): (Option<f64>, Option<f64>), by: bool) {
    let at = offset(id);
    let new = |v: Option<f64>, at: f64| v.map_or(at, |v| if !v.is_finite() { if by { at } else { 0.0 } } else if by { at + v } else { v });
    scroll_to(id, (new(x, at.0), new(y, at.1)));
}

pub(super) fn members(vm: &mut Vm, id: ContextId, g: Obj) {
    for name in ["scroll", "scrollTo", "scrollBy"] {
        member_op(vm, g, id, name, 0, w_scroll);
    }
    member_op(vm, g, id, "getSelection", 0, w_get_selection);
    for name in ["scrollX", "scrollY", "pageXOffset", "pageYOffset"] {
        member_accessor(vm, g, id, name, w_offset, Some(w_replace), false);
    }
}

fn w_scroll(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let to = scroll_args(vm, ctx)?;
    go(slot_id(vm, ctx), to, slot_str(vm, ctx, 1) == "scrollBy");
    Ok(Value::Undefined)
}

fn w_offset(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let at = offset(slot_id(vm, ctx));
    Ok(num(if matches!(slot_str(vm, ctx, 1).as_str(), "scrollX" | "pageXOffset") { at.0 } else { at.1 }))
}

/// `getSelection()` of a frame's window (SR1886): its own document's.
fn w_get_selection(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let id = slot_id(vm, ctx);
    if !same_origin(incumbent(vm), id) || tree::get(id).is_none() {
        return Ok(Value::Null);
    }
    Ok(dom::selection::selection_of(vm, document_of(id)))
}

/// The frame of this engine that `el` is the document element of.
fn frame_with_root(el: usize) -> Option<ContextId> {
    let doc = dom::root_document(el);
    tree::by_document(doc).filter(|id| *id != TOP && dom::document_element_of(doc) == Some(el))
}

/// `scrollLeft` and `scrollTop` of element `el`, when that is in a frame's document: of the document for its root.
pub fn root_offset(el: usize) -> Option<(f32, f32)> {
    frame_with_root(el).map(|id| offset(id)).map(|o| (o.0 as f32, o.1 as f32)).or_else(|| tree::box_offset(el))
}

/// Scrolls the frame whose document element `el` is. False: it is none's.
pub fn scroll_root(el: usize, x: Option<f64>, y: Option<f64>, by: bool) -> bool {
    let id = frame_with_root(el);
    id.into_iter().for_each(|id| go(id, (x, y), by));
    id.is_some()
}
