// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Principia — shared-core
//!
//! SETTINGSFILES (rmbp-ledger B407, R98) — settings are FILES, one per domain, in `<home>/settings/`.
//!
//! The Be shape (MACPARITY §16 B1): the store everyone reads is split by DOMAIN into human-readable TOML
//! files the user can open, read and delete in Quarry. The keys, the schema and the bus are unchanged —
//! this module is only the rule that names a key's file ([`domain_of`]), the split ([`split`]) and the
//! file's text ([`render`]): an `# auto-saved <ISO time> by <who>` line at the top and the schema's `doc`
//! as a comment above every key. [`crate::PrefTree::parse`] reads it back (comments are skipped), so a
//! rendered file IS its tree. Nothing here does I/O: the kernel (`src/prefs.rs`) and the host bring it.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{PrefTree, PrefValue};

/// The folder in the home that holds the files.
pub const DIR: &str = "settings";

/// The six system domains, one per Settings pane family (R98).
pub const SYSTEM_DOMAINS: [&str; 7] = ["display", "login", "desktop", "sound", "trackpad", "notify", "general"];

/// The namespace a program's own settings live in: `app.<name>.<key>` -> `settings/<name>`.
pub const APP_NS: &str = "app";

/// PRINCIPIAFILES (B445): the single file before R98, relative to the home — migrated ONCE into the domain
/// files and deleted, by the kernel at load and by Principia (the host's writer of record). Both rings name it here.
pub const LEGACY: &str = ".config/unaos/preferences.toml";

/// VEIL-BOOT-STORE-R3 (rmbp-ledger B1146): the `system` keys the boot login screen reads before any login — the ONE list
/// the kernel's machine mirror (`prefs::machine_mirror`) copies into the no-session store. A relayed ring-3 SET (PREFS.ELF
/// forwards to the kernel's verb 17) commits through the same mirror, so there is no second list to drift.
pub const MACHINE_KEYS: &[&str] = &["accessibility.reduce_transparency", "accessibility.reduce_motion", "accessibility.increase_contrast", "accessibility.cursor_size", "accessibility.cvd", "accessibility.invert", "accessibility.shimmer", "accessibility.zoom", "accessibility.zoom_follow", "display.font_size"]; // A11Y-BOOT-SET (rmbp-ledger B1147, composed at the seat fold): the nine accessibility keys a boot-screen consumer paints; A11Y-BOOT-TEXT (rmbp-ledger B1153): the login form's text size (`video::text`'s Ui face follows it, `text::follow_prefs`), the applied form of accessibility.text_size, which stays out (its mirror would arm settings' bit-3 write-back on a no-session read)

/// PRINCIPIAFILES (B445): the `by` of a domain's `# auto-saved` line when no explicit writer is named — the pane
/// that owns a system domain, else the program the domain belongs to. The kernel and Principia both stamp with it.
pub fn writer_of(domain: &str) -> String {
    if SYSTEM_DOMAINS.contains(&domain) {
        String::from(pane_of(domain))
    } else {
        alloc::format!("the program {}", domain)
    }
}

/// The domain (the file name under [`DIR`]) `ns`/`key` is stored in.
pub fn domain_of(ns: &str, key: &str) -> String {
    let first = key.split('.').next().unwrap_or("");
    let d = match ns {
        "system" => match first {
            "display" if key == "display.wallpaper" => "desktop",
            "display" => "display",
            "dock" => "desktop",
            "login" => "login",
            "audio" => "sound",
            "pointer" | "trackpad" => "trackpad",
            "notify" => crate::notify::DOMAIN,
            _ => "general",
        },
        APP_NS => return String::from(first),
        other => other,
    };
    String::from(d)
}

/// A domain name is one key segment that does not collide with the swap's temp (`<d>.new`, the host's per-writer
/// `<d>.new.<tag>`) or the host's lock file (`<d>.lock`): a segment carries no `.` (PREFS-SWAP-LOCK, SR644).
pub fn valid_domain(d: &str) -> bool {
    crate::valid_segment(d)
}

/// The domains a listing of the settings folder names (a `<d>.new` alone counts: its swap was interrupted). A FAT folder
/// lists `general` as `GENERAL`, and a second domain by that name would be saved over the first one's file (LEDGER
/// SR10714): a name with no small letter is the small-letter one when the volume `finds` a file by it.
pub fn listed<'a>(names: impl Iterator<Item = &'a str>, finds: impl Fn(&str) -> bool) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for n in names {
        let low = n.to_ascii_lowercase();
        let n = if n == n.to_ascii_uppercase() && n != low && finds(&low) { low } else { String::from(n) };
        let d = n.strip_suffix(".new").unwrap_or(&n);
        if valid_domain(d) && !v.iter().any(|x| x == d) {
            v.push(String::from(d));
        }
    }
    v
}

/// The settings pane (or the program) a domain belongs to — the `by` of a write made from Settings.
pub fn pane_of(domain: &str) -> &'static str {
    match domain {
        "display" => "Settings Display pane",
        "login" => "Settings Login Items pane",
        "desktop" => "Settings General pane (dock, wallpaper)",
        "sound" => "Settings General pane (volume)",
        "trackpad" => "Settings General pane (pointer)",
        "notify" => "Settings Notifications pane",
        "general" => "Settings",
        _ => "a program",
    }
}

/// Split a tree into one tree per domain, sorted by domain.
pub fn split(t: &PrefTree) -> BTreeMap<String, PrefTree> {
    let mut out: BTreeMap<String, PrefTree> = BTreeMap::new();
    for (ns, k, v) in t.entries() {
        let _ = out.entry(domain_of(ns, k)).or_default().set(ns, k, v.clone());
    }
    out
}

/// The part of `t` stored in `domain`.
pub fn part(t: &PrefTree, domain: &str) -> PrefTree {
    let mut p = PrefTree::new();
    for (ns, k, v) in t.entries() {
        if domain_of(ns, k) == domain {
            let _ = p.set(ns, k, v.clone());
        }
    }
    p
}

/// Remove every key of `domain` from `t`; answers what was removed.
pub fn clear(t: &mut PrefTree, domain: &str) -> Vec<(String, String)> {
    let gone: Vec<(String, String)> =
        t.entries().filter(|(ns, k, _)| domain_of(ns, k) == domain).map(|(ns, k, _)| (String::from(ns), String::from(k))).collect();
    for (ns, k) in &gone {
        t.remove(ns, k);
    }
    gone
}

/// Merge `from` into `into` (a key already in `into` is replaced).
pub fn merge(into: &mut PrefTree, from: &PrefTree) {
    for (ns, k, v) in from.entries() {
        let _ = into.set(ns, k, v.clone());
    }
}

/// One comment line: no newline survives, so a doc cannot end the comment.
fn comment(out: &mut String, s: &str) {
    out.push_str("# ");
    for c in s.chars() {
        out.push(if c == '\n' || c == '\r' { ' ' } else { c });
    }
    out.push('\n');
}

/// The file text of one domain: a title, `# auto-saved <iso> by <by>`, then one `[ns]` table per namespace
/// with every key on its own dotted line under the comment `doc(ns, key)` answers (the schema's `doc`, or a
/// program's declared one). `PrefTree::parse` of the text is `t`.
pub fn render(domain: &str, t: &PrefTree, iso: &str, by: &str, doc: &dyn Fn(&str, &str) -> Option<String>) -> String {
    let mut out = String::new();
    comment(&mut out, &alloc::format!("settings/{} — UnaOS settings, one file per domain (R98). Edit with care; delete this file to reset these to their defaults.", domain));
    comment(&mut out, &alloc::format!("auto-saved {} by {}", iso, by));
    for ns in t.namespaces() {
        out.push('\n');
        out.push('[');
        out.push_str(ns);
        out.push_str("]\n");
        for (k, v) in t.list(ns) {
            if let Some(d) = doc(ns, k) {
                comment(&mut out, &d);
            }
            out.push_str(k);
            out.push_str(" = ");
            out.push_str(&v.to_literal());
            out.push('\n');
        }
    }
    out
}

/// The schema's `doc` for a declared key (the `doc` closure most callers pass to [`render`]).
pub fn schema_doc(ns: &str, key: &str) -> Option<String> {
    crate::schema::lookup(ns, key).map(|k| String::from(k.doc)).or_else(|| if ns == "system" { crate::notify::doc(key) } else { None })
}

/// `(iso, by)` from a rendered file's `# auto-saved <iso> by <by>` line.
pub fn stamp_of(text: &str) -> Option<(&str, &str)> {
    let l = text.lines().take(4).find_map(|l| l.strip_prefix("# auto-saved "))?;
    l.split_once(" by ")
}

/// `ns.key = literal` lines of a parsed file (Get Info's list).
pub fn key_lines(t: &PrefTree) -> Vec<String> {
    t.entries().map(|(ns, k, v): (&str, &str, &PrefValue)| alloc::format!("{}.{} = {}", ns, k, v.to_literal())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domains() {
        assert_eq!(domain_of("system", "display.brightness"), "display");
        assert_eq!(domain_of("system", "display.wallpaper"), "desktop");
        assert_eq!(domain_of("system", "dock.pins"), "desktop");
        assert_eq!(domain_of("system", "login.items"), "login");
        assert_eq!(domain_of("system", "audio.volume"), "sound");
        assert_eq!(domain_of("system", "pointer.speed"), "trackpad");
        assert_eq!(domain_of("system", "power.lowbat_shutdown_pct"), "general");
        assert_eq!(domain_of("system", "settings.tab"), "general");
        assert_eq!(domain_of("app", "lumen.window.frame"), "lumen");
        assert_eq!(domain_of("vein", "provider"), "vein");
        // Every schema row lands in a system domain or its own namespace's.
        for r in crate::schema::SCHEMA {
            let d = domain_of(r.ns, r.key);
            assert!(valid_domain(&d));
            assert!(SYSTEM_DOMAINS.contains(&d.as_str()) || d == r.ns, "{}.{}", r.ns, r.key);
        }
    }

    #[test]
    fn rendered_file_is_its_tree() {
        let mut t = PrefTree::new();
        t.set("system", "display.brightness", PrefValue::Int(9)).unwrap();
        t.set("system", "display.font", PrefValue::Str(String::from("serif"))).unwrap();
        t.set("system", "audio.mute", PrefValue::Bool(true)).unwrap();
        t.set("app", "lumen.window.frame", PrefValue::Str(String::from("10,20,800,600"))).unwrap();
        t.set("vein", "temperature", PrefValue::Float(0.5)).unwrap();
        let parts = split(&t);
        assert_eq!(parts.keys().map(String::as_str).collect::<Vec<_>>(), ["display", "lumen", "sound", "vein"]);
        let mut back = PrefTree::new();
        for (d, p) in &parts {
            let text = render(d, p, "2026-10-06T12:00:00Z", "Settings Display pane", &schema_doc);
            assert_eq!(stamp_of(&text), Some(("2026-10-06T12:00:00Z", "Settings Display pane")));
            let parsed = PrefTree::parse(&text).unwrap();
            assert_eq!(&parsed, p, "{}", text);
            merge(&mut back, &parsed);
        }
        assert_eq!(back, t);
        let disp = render("display", &parts["display"], "t", "x", &schema_doc);
        assert!(disp.contains("# ") && disp.contains("\n[system]\n") && disp.contains("display.brightness = 9\n"), "{}", disp);
        let doc = crate::schema::lookup("system", "display.brightness").unwrap().doc;
        assert!(disp.contains(&alloc::format!("# {}\ndisplay.brightness = 9", doc.replace('\n', " "))), "{}", disp);
        let mut c = t.clone();
        assert_eq!(clear(&mut c, "display").len(), 2);
        assert_eq!(c.get("system", "display.brightness"), None);
        assert_eq!(part(&c, "sound"), parts["sound"]);
    }

    // VEIL-BOOT-STORE-R3 (rmbp-ledger B1146): every machine key is a `system` schema row Settings writes, stored in a
    // system domain, listed once — a typo or a renamed schema key fails here instead of silently stopping the mirror.
    // MACHINE-KEY-DEFAULT-PIN (rmbp-ledger B1160, named in-place hunk): and every machine key's schema default is STATIC
    // (`Default::Int`/`Float`/`Bool`/`Str`). The boot screen reads a key ABSENT from the machine file as that one value
    // (`settings::a11y_load("machine")`, `crystal::login_reduce_load`'s `unwrap_or`), so the mirror's `=unset` arm
    // (`prefs::machine_mirror`'s `None`, MACHINE-UNSET B1154) and a written default literal mean the same boot. A
    // `Consumer` default has no value to read and a `Rule` default depends on the session's environment: either would make
    // an absent machine key ambiguous, so it fails here. PREFS-UNSET-VERB (rmbp-ledger B1161) rests on this pin: an
    // operator unset of a machine key reaches the mirror as `None`, the key leaves the machine file, and boot 2 reads the
    // same static default. (That a static default is admissible for its kind is `schema::tests`' well-formed table check.)
    #[test]
    fn machine_keys() {
        assert!(!MACHINE_KEYS.is_empty());
        for (i, k) in MACHINE_KEYS.iter().enumerate() {
            let row = crate::schema::lookup("system", k).unwrap_or_else(|| panic!("system.{} is not a schema row", k));
            assert!(row.writers.contains(&crate::schema::Writer::Settings), "system.{}", k);
            assert!(SYSTEM_DOMAINS.contains(&domain_of("system", k).as_str()), "system.{}", k);
            assert!(!MACHINE_KEYS[..i].contains(k), "system.{} listed twice", k);
            assert!(matches!(row.default, crate::schema::Default::Int(_) | crate::schema::Default::Float(_) | crate::schema::Default::Bool(_) | crate::schema::Default::Str(_)), "system.{} default is {:?}: a machine key needs a static default", k, row.default); // MACHINE-KEY-DEFAULT-PIN (B1160)
        }
    }
}

// ---- PREFS-SWAP-LOCK (SR644): the swap and lock NAMES of a domain (named tail block) ----
// Two host writers (lumen's and una's Principias) over ONE `<home>/settings` shared the swap name `<d>.new`: one
// writer's rename could carry the other's half-written file. The host now writes `<d>.new.<tag>` (a per-writer tag)
// under the advisory lock file `<d>.lock`. Only the NAMES live here (pure, no I/O); the kernel's one-writer road keeps
// its own `<d>.new` literal and calls none of these.

/// The swap file a writer renders `d` into: `<d>.new` (the kernel's) or, with a tag, `<d>.new.<tag>` (the host's).
pub fn swap_name(d: &str, tag: Option<&str>) -> String {
    match tag {
        Some(t) => alloc::format!("{}.new.{}", d, t),
        None => alloc::format!("{}.new", d),
    }
}

/// The domain whose swap `name` is: `<d>.new` or `<d>.new.<tag>` with `d` a valid domain and `tag` one segment.
/// Anything else (a domain file, `<d>.lock`, `<d>.new.`, `<d>.new.a.b`) is `None`.
pub fn swap_of(name: &str) -> Option<&str> {
    let (d, rest) = name.split_once('.')?;
    let ok = rest == "new" || rest.strip_prefix("new.").is_some_and(crate::valid_segment);
    (ok && valid_domain(d)).then_some(d)
}

/// The host's advisory lock file for `d`: `<d>.lock` (never a domain, never a swap).
pub fn lock_name(d: &str) -> String {
    alloc::format!("{}.lock", d)
}
