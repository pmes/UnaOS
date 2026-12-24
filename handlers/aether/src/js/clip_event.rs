// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AETHER-PASTE-EVENT (LEDGER SR1890): the `paste` and `copy` events of the person's own paste and copy (Clipboard API and events 4).
//!
//! CHARTER: Aether, binding.
//!
//! The event's `clipboardData` holds the text while the event is dispatched, for its listeners and the microtasks they queue, and
//! nothing after it, as Chromium 158 (evidence/wave36-seat/aetherselect/paste.txt, paste2.txt). Nothing else keeps it. The object
//! is made and emptied by two functions of the DataTransfer prelude that no page can name.

use super::events::{dispatch, new_event, view_of};
use super::idl::{root, s, unroot};
use super::{page, TargetKey};
use js_core::vm::*;

/// Keeps the two functions the prelude answered with.
pub(super) fn keep(vm: &mut Vm, two: Value) {
    if let Value::Object(_) = two {
        root(vm, two.clone());
        page(|p| p.transfer = Some(two));
    }
}

fn helper(vm: &mut Vm, i: u32, arg: Value) -> Option<Value> {
    let Value::Object(two) = page(|p| p.transfer.clone())? else { return None };
    let f = vm.get(two, &PropertyKey::Index(i)).ok()?;
    super::enter(vm, "clipboard-data", |vm| vm.call(&f, &Value::Undefined, &[arg]).ok())?
}

/// Dispatches the trusted event `ty` at node `t`; `text` is what its clipboardData holds. Whether no listener canceled it, and what
/// clipboardData held at the end.
pub fn fire(vm: &mut Vm, t: usize, ty: &str, text: Option<&str>) -> (bool, String) {
    if super::engine_poisoned() {
        return (true, String::new());
    }
    // No host entry around the dispatch: each listener's microtasks run after it, while the text is still there.
    {
        let Some(data) = helper(vm, 0, text.map_or(Value::Null, s)) else { return (true, String::new()) };
        let rd = root(vm, data.clone());
        let init = vm.new_plain_object();
        let ri = root(vm, Value::Object(init));
        let view = view_of(vm, t);
        let _ = vm.create_data_property(init, PropertyKey::from_str("view"), view);
        let _ = vm.create_data_property(init, PropertyKey::from_str("clipboardData"), data.clone());
        let e = new_event(vm, "ClipboardEvent", ty, true, true, Some(init));
        super::events::set_flag(vm, e, super::events::F_COMPOSED, true);
        let re = root(vm, Value::Object(e));
        let (ok, _) = dispatch(vm, e, TargetKey::Node(t));
        // The dispatch is over: from here on the object is empty, whoever kept it.
        let held = match helper(vm, 1, data) {
            Some(v) => vm.to_string(&v).map(|t| t.to_rust()).unwrap_or_default(),
            None => String::new(),
        };
        unroot(vm, re);
        unroot(vm, ri);
        unroot(vm, rd);
        (ok, held)
    }
}
