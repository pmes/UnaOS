// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! `window.open` and the windows it makes (`js/frames.rs`'s, moved out of it for SR1743).

use super::*;

// =================================================================================================
// AETHERWPT3 (SR138): the window open steps (HTML §7.2.2.1) and auxiliary browsing contexts (§7.3.1.4)
// =================================================================================================

/// HTML §7.2.2.1 "window feature separator": ASCII whitespace, `=` or `,`.
fn is_feature_sep(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{0C}' | '\r' | ' ' | '=' | ',')
}

/// §7.2.2.1 "normalizing the feature name".
fn normalize_feature_name(n: &str) -> &str {
    match n {
        "screenx" => "left",
        "screeny" => "top",
        "innerwidth" => "width",
        "innerheight" => "height",
        other => other,
    }
}

/// §7.2.2.1 "tokenize the features argument": (name, value) pairs, names and values ASCII-lowercased, a
/// later duplicate replacing an earlier one.
pub fn tokenize_features(features: &str) -> Vec<(String, String)> {
    let cs: Vec<char> = features.chars().collect();
    let mut out: Vec<(String, String)> = Vec::new();
    let mut pos = 0usize;
    while pos < cs.len() {
        while pos < cs.len() && is_feature_sep(cs[pos]) {
            pos += 1;
        }
        let mut name = String::new();
        while pos < cs.len() && !is_feature_sep(cs[pos]) {
            name.push(cs[pos].to_ascii_lowercase());
            pos += 1;
        }
        let name = normalize_feature_name(&name).to_string();
        while pos < cs.len() && cs[pos] != '=' {
            if cs[pos] == ',' || !is_feature_sep(cs[pos]) {
                break;
            }
            pos += 1;
        }
        let mut value = String::new();
        if pos < cs.len() && is_feature_sep(cs[pos]) {
            while pos < cs.len() && is_feature_sep(cs[pos]) {
                if cs[pos] == ',' {
                    break;
                }
                pos += 1;
            }
            while pos < cs.len() && !is_feature_sep(cs[pos]) {
                value.push(cs[pos].to_ascii_lowercase());
                pos += 1;
            }
        }
        if !name.is_empty() {
            match out.iter_mut().find(|(k, _)| *k == name) {
                Some(e) => e.1 = value,
                None => out.push((name, value)),
            }
        }
    }
    out
}

/// HTML §2.3.4.1 "rules for parsing integers".
fn parse_integer(v: &str) -> Option<i64> {
    let t = v.trim_start_matches(['\t', '\n', '\u{0C}', '\r', ' ']);
    let (neg, digits) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let d: String = digits.chars().take_while(char::is_ascii_digit).collect();
    if d.is_empty() {
        return None;
    }
    let n: i64 = d.chars().take(18).collect::<String>().parse().ok()?;
    Some(if neg { -n } else { n })
}

/// §7.2.2.1 "parse a boolean feature".
pub fn parse_boolean_feature(v: &str) -> bool {
    if v.is_empty() || v == "yes" || v == "true" {
        return true;
    }
    parse_integer(v).unwrap_or(0) != 0
}

/// The window type the rules for choosing a navigable return (§7.3.1.7).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum WindowType {
    Existing,
    NewUnrestricted,
    NewNoOpener,
}

/// The browsing-context name of context `id` (the top's is its global's `name`).
fn name_of(vm: &mut Vm, id: ContextId) -> String {
    if id == TOP {
        let g = vm.realms[0].global;
        return match vm.get(g, &PropertyKey::from_str("name")) {
            Ok(Value::String(st)) => st.to_rust(),
            _ => String::new(),
        };
    }
    tree::get(id).map(|c| c.name).unwrap_or_default()
}

/// §7.3.1.4 "create a new auxiliary browsing context": a top-level traversable with the initial about:blank,
/// its origin the creator's (an opaque one when there is no opener), named `name`.
fn create_aux(vm: &mut Vm, source: ContextId, name: &str, opener: Option<ContextId>) -> Option<ContextId> {
    let doc = dom::new_document(true, "text/html", "about:blank");
    populate(doc, "");
    let sandbox = tree::get(source).and_then(|c| c.sandbox);
    let id = tree::create(TOP, doc, doc, "about:blank", &origin_of(source), name, sandbox)?;
    tree::update(id, |c| {
        c.parent = None;
        c.container = None;
        if opener.is_none() || sandbox.is_some_and(|s| !s.same_origin) {
            c.origin = format!("null#{id}");
        }
    });
    AUX.with(|a| a.borrow_mut().insert(id, Aux { opener, closing: false, maker: source, front: tab::front() }));
    attach_realm(vm, id, doc);
    if opener.is_some() && sandbox.is_some_and(|s| !s.same_origin) {
        windows::make_other(vm, id); // of an origin of its own: the subset, not nothing (SR1950)
    }
    Some(id)
}

/// §7.3.1.7 "the rules for choosing a navigable" for `name` from `current`.
fn choose_navigable(vm: &mut Vm, name: &str, current: ContextId, noopener: bool, url: Option<&str>) -> (Option<ContextId>, WindowType) {
    let lower = name.to_ascii_lowercase();
    if lower.is_empty() || lower == "_self" {
        return (Some(current), WindowType::Existing);
    }
    if lower == "_parent" {
        return (Some(tree::get(current).and_then(|c| c.parent).unwrap_or(current)), WindowType::Existing);
    }
    if lower == "_top" {
        return (Some(tree::ancestors(current).last().copied().unwrap_or(current)), WindowType::Existing);
    }
    if lower != "_blank" {
        ensure(vm);
        let mut ids: Vec<ContextId> = tree::all().into_iter().map(|c| c.id).collect();
        ids.retain(|id| !aux(*id).is_some_and(|a| a.closing));
        // The current context's own tree first (the most related), then the rest in creation order.
        ids.sort_by_key(|id| *id != current);
        for id in ids {
            if name_of(vm, id) == name {
                return (Some(id), WindowType::Existing);
            }
        }
    }
    // A new top-level traversable: by the one rule for them (SR1949).
    if !tab::may_name(url) || !tab::may_open(current, false) {
        return (None, WindowType::Existing);
    }
    let target_name = if lower == "_blank" { "" } else { name };
    if noopener {
        (create_aux(vm, current, target_name, None), WindowType::NewNoOpener)
    } else {
        (create_aux(vm, current, target_name, Some(current)), WindowType::NewUnrestricted)
    }
}

/// The optional DOMString argument `i` with its default.
fn opt_string(vm: &mut Vm, ctx: &CallCtx, i: usize, default: &str, null_is_empty: bool) -> JsResult<String> {
    match arg(vm, ctx, i) {
        Value::Undefined => Ok(default.to_string()),
        Value::Null if null_is_empty => Ok(String::new()),
        v => string(vm, &v),
    }
}

/// HTML §7.2.2.1 "window open steps" for `open(url, target, features)` called on context `source`'s window:
/// parse the URL against the source document (SyntaxError), the features (`noopener`, `noreferrer`), the
/// rules for choosing a navigable, a navigation of the chosen one, and its WindowProxy unless `noopener`.
pub fn window_open(vm: &mut Vm, ctx: &CallCtx, source: ContextId) -> JsResult<Value> {
    let url = opt_string(vm, ctx, 0, "", false)?;
    let mut target = opt_string(vm, ctx, 1, "_blank", false)?;
    let features = opt_string(vm, ctx, 2, "", true)?;
    let mut url_record: Option<String> = None;
    if !url.is_empty() {
        match dom::resolve_url(document_of(source), &url).filter(|u| url::Url::parse(u).is_ok()) {
            Some(u) => url_record = Some(u),
            None => {
                return throw_dom(vm, "SyntaxError", &format!("Failed to execute 'open' on 'Window': Unable to open a window with invalid URL '{url}'."));
            }
        }
    }
    if target.is_empty() {
        target = "_blank".into();
    }
    let tokens = tokenize_features(&features);
    let flag = |k: &str| tokens.iter().find(|(n, _)| n == k).is_some_and(|(_, v)| parse_boolean_feature(v));
    let noreferrer = flag("noreferrer");
    let noopener = flag("noopener") || noreferrer;
    // SR1743: in a frame's engine the page around it is a window elsewhere.
    let up = if crate::frame_identity::is_frame() && tree::ancestors(source).last().copied().unwrap_or(source) == TOP {
        match target.to_ascii_lowercase().as_str() {
            "_top" => tree::with_post(|p| Some(p.hub.top)),
            "_parent" if source == TOP => tree::with_post(|p| p.hub.parent(p.me)),
            _ => None,
        }
    } else {
        None
    };
    if let Some(w) = up {
        if let Some(u) = url_record {
            if !tree::wid_of(source).is_some_and(|from| windows::may_navigate(from, w)) {
                crate::js::host::console_out(2, &format!("Unsafe attempt to initiate navigation for the page around this frame to '{}'.", crate::js::clip(&u, 120)));
                return Ok(Value::Null);
            }
            windows::go(vm, source, w, &u)?;
        }
        return Ok(if noopener { Value::Null } else { windows::window(vm, w) });
    }
    let (chosen, wtype) = choose_navigable(vm, &target, source, noopener, url_record.as_deref());
    let Some(chosen) = chosen else { return Ok(Value::Null) };
    match wtype {
        WindowType::NewUnrestricted | WindowType::NewNoOpener => {
            // about:blank (or no URL) keeps the initial about:blank document; anything else navigates.
            if let Some(u) = url_record.filter(|u| !is_about_blank(u)) {
                queue_nav(chosen, u, None);
            }
        }
        WindowType::Existing => {
            if let Some(u) = url_record {
                if chosen == TOP {
                    crate::js::window::navigate_from_link(vm, &u)?;
                } else {
                    navigate_ctx(vm, chosen, &u)?;
                }
            }
        }
    }
    if noopener || wtype == WindowType::NewNoOpener {
        return Ok(Value::Null);
    }
    Ok(window_for(vm, chosen))
}
