// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU Lesser General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU Lesser General Public License for more details.
//
// You should have received a copy of the GNU Lesser General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! UNAFSCONTRACT2 (LEDGER SR10246): the WHOLE public API of `UnaFS` on an instance that is not Settled.
//!
//! The list of entry points is derived from the source. UNAFSCONTRACT3 (LEDGER SR10250): by a scanner, not by line
//! shapes — every `.rs` file under `src/` is read, comments, strings, raw strings and char literals are blanked, and
//! every `impl` whose self type (last path segment, any generics, any bounds, any `where`) is `UnaFS` or an alias of it
//! (`type X = UnaFS<...>` anywhere in `src/`) contributes each item at depth 0 that is exactly `pub` then any of `const`,
//! `async`, `unsafe`, `extern "..."` then `fn`; a trait impl for it contributes its fns as `Trait::name`; free `pub fn`s
//! whose signature names the type are listed as `free::name`; the struct's fields must all be non-`pub`; `macro_rules!`
//! bodies must not name the type; [`FORBIDDEN`] names must be absent. Each name must be classified in [`CLASSES`];
//! a name in the source and not here, or here and not in the source, fails [`every_public_fn_is_classified`], and the
//! count of each class is pinned, so a new public function cannot arrive unclassified or slip into an exempt class
//! unnoticed. Every Mutate entry is then called on a Poisoned and on an Unknown instance, autocommit on and off: it must
//! answer `MustRemount` (the verbs `NotLanded { MustRemount, unwound: false }`, the `*_answer` twins `Refused`) with zero
//! device reads and zero writes. Every Read entry must answer exactly what the same read answers on a new mount of the
//! medium (the read view), with zero writes, and `MustRemount` when the device cannot be read.

#[path = "common/replace_harness.rs"]
mod harness;
use harness::*;

use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Class {
    /// Changes the volume (or would): refused with `MustRemount` before any I/O on a non-Settled instance.
    Mutate,
    /// Reads the tree: the read view (the committed tree), never RAM of a transaction that did not land.
    Read,
    /// Infallible, describes this instance (rustdoc says what on a non-Settled one).
    Accessor,
    /// Instance configuration, no I/O.
    Config,
    /// Makes an instance.
    Lifecycle,
    /// Settles a doubt an answer carried.
    Resolve,
    /// A trait's method (`Drop`, the bandy bus).
    Trait,
    /// Compiled only under the non-default `test-device` feature (this crate's tests).
    TestOnly,
}
use Class::*;

const CLASSES: &[(&str, Class)] = &[
    ("format", Lifecycle),
    ("format_with_version", Lifecycle),
    ("mount", Lifecycle),
    ("mount_with_key", Lifecycle),
    ("mount_with", Lifecycle),
    ("mount_view", Lifecycle), // ROVIEW (SR10472)
    ("set_autocommit", Config),
    ("set_map_cache_budget", Config),
    ("hold_fresh", Config),
    ("take_again", Config),
    ("resume_again", Config),
    ("set_versioning", Config),
    ("root_generation", Accessor),
    ("rocompat", Accessor),
    ("read_only", Accessor),
    ("standing", Accessor),
    ("superblock", Accessor),
    ("device", Accessor),
    ("into_device", Lifecycle),
    ("read_block_raw", Read),
    ("resolve_doubt", Resolve),
    ("test_device_mut", TestOnly),
    ("test_identity_cap", TestOnly),
    ("Drop::drop", Trait),
    ("BandyMember::publish", Trait),
    ("reload", Lifecycle), // MASKEDBIND (SR10299): a new mount in place
    ("reload_after", Lifecycle),
    ("reopen_writes", Lifecycle), // UNWINDPOISON (SR10338): the reload, when the mount is closed
    ("close_writes", Lifecycle),
    ("set_auto_reopen", Config),
    ("set_saved_reads", Config),
    ("writes_closed", Accessor),
    ("gate_hits", Accessor),
    ("flush_settled", Accessor),
    ("flush_held", Accessor),
    ("mount_instance", Accessor),
    ("change_of", Accessor), // KEPTPAGES (SR10795)
    ("child_of", Read), // the name cache of a Linux program (SR10795)
    ("view_number", Accessor),
    ("last_stamp", Accessor), // SR10806
    ("no_room_under", Accessor),
    ("stamp", Config),
    ("root_write_in_doubt", Accessor),
    ("ram_clean", Accessor),
    ("free::grow", Lifecycle),
    ("free::migrate_into", Lifecycle),
    ("free::migrate_k8_into", Lifecycle),
    ("free_blocks", Accessor),
    ("reserve_blocks", Accessor),
    ("no_space_kind", Accessor),
    ("commit_stats", Accessor),
    ("map_stats", Accessor),
    ("map_shape", Accessor),
    ("map_block_total", Accessor),
    ("key_slot", Accessor),
    ("has_staged", Accessor),
    ("holds_staged", Accessor),
    ("fresh_held", Accessor),
    ("inode_block", Accessor),
    ("versioning", Accessor),
    ("version_bound_blocks", Accessor),
    ("last_permitted", Accessor), // UNAFSPERMIT (SR10262)
    ("set_key_slot", Mutate),
    ("replace_key_slot", Mutate),
    ("commit", Mutate),
    ("commit_answer", Mutate),
    ("stage", Mutate),
    ("stage_answer", Mutate),
    ("flip", Mutate),
    ("flip_answer", Mutate),
    ("sync_metadata", Mutate),
    ("create_inode", Mutate),
    ("write_data", Mutate),
    ("truncate_data", Mutate),
    ("replace_data", Mutate),
    ("replace_fresh", Mutate),
    ("rename_over", Mutate), // UNLINKRING-SAVE (SR10262)
    ("mkdir", Mutate),
    ("create_file", Mutate),
    ("create_files_batch", Mutate),
    ("set_attribute", Mutate),
    ("unlink", Mutate),
    ("rmdir", Mutate),
    ("rename", Mutate),
    ("relink", Mutate), // HELDHOME (SR10305)
    ("remove_attribute", Mutate),
    ("snapshot_create", Mutate),
    ("snapshot_drop", Mutate),
    ("snapshot_drop_enqueue", Mutate),
    ("reclaim_enqueue", Mutate),
    ("reclaim_drain", Mutate),
    ("set_times", Mutate),
    ("set_stamps", Mutate),
    ("grow", Mutate),
    ("grow_interrupted_before_superblock", Mutate),
    ("migrate_interrupted_before_superblock", Mutate),
    ("restore_version", Mutate),
    ("with_room_permit", Mutate), // UNAFSPERMIT (SR10262): the scope itself does no I/O; the op inside meets the gate
    ("drop_versions", Mutate),
    ("name_index_build_step", Mutate),
    ("name_index_mark", Mutate),
    ("reindex_names", Mutate),
    ("name_index_drop", Mutate),
    ("fsck", Mutate), // fsck(true); fsck(false) is checked with the reads
    ("recover", Mutate),
    ("read_inode", Read),
    ("read_data", Read),
    ("ls", Read),
    ("ls_visit", Read),
    ("resolve_path", Read),
    ("get_attribute", Read),
    ("snapshot_index", Read),
    ("open_snapshot", Read),
    ("reclaim_queue", Read),
    ("query", Read),
    ("query_limited", Read),
    ("query_inodes", Read),
    ("catalog_record", Read),
    ("path_of", Read),
    ("stat", Read),
    ("version_ledger", Read),
    ("versions", Read),
    ("read_version", Read),
    ("version_census", Read),
    ("snapshot_blocks", Read), // UNAFSPERMIT (SR10262, R3-D)
    ("permit_frees", Read), // UNAFSPERMIT (SR10262): the cloud seat's estimate
    ("replace_fresh_room", Read), // UNAFSPERMIT (SR10262, review A1): replace_fresh's charge
    ("versions_hand_over", Mutate), // SR10927
    ("rename_over_room", Read), // UNLINKRING-SAVE (SR10262, review N1): rename_over's charge
    ("name_index_ready", Read),
    ("name_index_count", Read),
    ("name_index_check", Read),
    ("find_names", Read),
    ("name_ids", Read), // HELDHOME (SR10305): find_names in two halves
    ("name_hits", Read),
    ("is_dirty", Read),
];

/// Pinned counts per class: a change here is a deliberate classification, never an accident.
const PINNED: &[(Class, usize)] =
    &[(Mutate, 44), (Read, 32), (Accessor, 32), (Config, 9), (Lifecycle, 14), (Trait, 2), (TestOnly, 2), (Resolve, 1)];

/// UNAFSCONTRACT3 (SR10250): names that must not exist on the type — an instance-level doubt or resolve could hand a
/// caller another commit's fate as its own (D1); `last_commit` was SR10246's.
const FORBIDDEN: &[&str] = &["doubt", "resolve", "last_commit"];


/// Source with comments (line, nested block), string literals (plain, byte, raw with any #s) and char literals blanked to
/// spaces (newlines kept), so braces and keywords inside them never count. A lifetime (`'a`) is kept.
fn strip(src: &str) -> String {
    let b = src.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    let blank = |out: &mut Vec<u8>, c: u8| out.push(if c == b'\n' { b'\n' } else { b' ' });
    while i < b.len() {
        let c = b[i];
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                out.push(b' ');
                i += 1;
            }
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            let mut depth = 0;
            while i < b.len() {
                if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    out.extend_from_slice(b"  ");
                    i += 2;
                } else if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    out.extend_from_slice(b"  ");
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    blank(&mut out, b[i]);
                    i += 1;
                }
            }
        } else if (c == b'r' || (c == b'b' && b.get(i + 1) == Some(&b'r')))
            && !b.get(i.wrapping_sub(1)).is_some_and(|p| p.is_ascii_alphanumeric() || *p == b'_')
            && {
                let mut j = i + if c == b'b' { 2 } else { 1 };
                while b.get(j) == Some(&b'#') {
                    j += 1;
                }
                b.get(j) == Some(&b'"')
            }
        {
            let mut j = i + if c == b'b' { 2 } else { 1 };
            let mut hashes = 0;
            while b[j] == b'#' {
                hashes += 1;
                j += 1;
            }
            j += 1; // the opening quote
            for _ in i..j {
                out.push(b' ');
            }
            i = j;
            loop {
                if i >= b.len() {
                    break;
                }
                if b[i] == b'"' && (0..hashes).all(|k| b.get(i + 1 + k) == Some(&b'#')) {
                    for _ in 0..=hashes {
                        out.push(b' ');
                    }
                    i += 1 + hashes;
                    break;
                }
                blank(&mut out, b[i]);
                i += 1;
            }
        } else if c == b'"' {
            out.push(b' ');
            i += 1;
            while i < b.len() && b[i] != b'"' {
                if b[i] == b'\\' {
                    blank(&mut out, b[i]);
                    i += 1;
                }
                if i < b.len() {
                    blank(&mut out, b[i]);
                    i += 1;
                }
            }
            out.push(b' ');
            i += 1;
        } else if c == b'\'' {
            // A char literal: 'x', '\n', '\u{..}', '\''. A lifetime: 'ident not closed by a quote right after.
            let close = if b.get(i + 1) == Some(&b'\\') {
                (i + 2..b.len().min(i + 12)).find(|&k| b[k] == b'\'')
            } else if b.get(i + 2) == Some(&b'\'') {
                Some(i + 2)
            } else {
                // multi-byte UTF-8 char literal
                let s = &src[i + 1..];
                s.chars().next().and_then(|ch| {
                    let k = i + 1 + ch.len_utf8();
                    (b.get(k) == Some(&b'\'')).then_some(k)
                })
            };
            match close {
                Some(k) => {
                    for _ in i..=k {
                        out.push(b' ');
                    }
                    i = k + 1;
                }
                None => {
                    out.push(c);
                    i += 1;
                }
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Id(String),
    P(char),
}

fn toks(s: &str) -> Vec<Tok> {
    let c: Vec<char> = s.chars().collect();
    let mut v = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if c[i].is_alphanumeric() || c[i] == '_' {
            let st = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            v.push(Tok::Id(c[st..i].iter().collect()));
        } else if c[i] == '\'' && c.get(i + 1).is_some_and(|x| x.is_alphabetic() || *x == '_') {
            // lifetime: keep as one identifier token
            let st = i;
            i += 1;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            v.push(Tok::Id(c[st..i].iter().collect()));
        } else if c[i] == '-' && c.get(i + 1) == Some(&'>') {
            v.push(Tok::P('→')); // `->` is one token: its `>` never closes a generic
            i += 2;
        } else if c[i] == '=' && c.get(i + 1) == Some(&'>') {
            v.push(Tok::P('⇒'));
            i += 2;
        } else if c[i].is_whitespace() {
            i += 1;
        } else {
            v.push(Tok::P(c[i]));
            i += 1;
        }
    }
    v
}

/// What the scan found: inherent public fns of the type (name), trait-impl fns (`Trait::name`), public fields, macro
/// bodies naming the type.
#[derive(Default, Debug)]
struct Scan {
    inherent: Vec<(String, String)>, // (file, name)
    traits: Vec<(String, String)>,
    pub_fields: Vec<String>,
    impls: usize,
    macro_hits: usize,
}

fn is_id(t: Option<&Tok>, s: &str) -> bool {
    matches!(t, Some(Tok::Id(x)) if x == s)
}

/// The self type's last path segment of an impl header `impl<...> [Trait for] Path<...> [where ...]` given the tokens
/// between `impl` and the body's `{`; `(trait_name, self_name)`.
fn header(h: &[Tok]) -> (Option<String>, Option<String>) {
    // drop the impl generics
    let mut i = 0;
    if h.first() == Some(&Tok::P('<')) {
        let mut d = 0;
        while i < h.len() {
            match h[i] {
                Tok::P('<') => d += 1,
                Tok::P('>') => {
                    d -= 1;
                    if d == 0 {
                        i += 1;
                        break;
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }
    // cut a where clause
    let end = (i..h.len()).find(|&k| is_id(h.get(k), "where")).unwrap_or(h.len());
    let body = &h[i..end];
    // split on a top-level `for`
    let mut d = 0;
    let mut split = None;
    for (k, t) in body.iter().enumerate() {
        match t {
            Tok::P('<') => d += 1,
            Tok::P('>') => d -= 1,
            Tok::Id(x) if x == "for" && d == 0 => {
                split = Some(k);
                break;
            }
            _ => {}
        }
    }
    let last_seg = |p: &[Tok]| -> Option<String> {
        let mut d = 0;
        let mut name = None;
        for t in p {
            match t {
                Tok::P('<') => d += 1,
                Tok::P('>') => d -= 1,
                Tok::Id(x) if d == 0 && x != "dyn" && x != "mut" => name = Some(x.clone()),
                _ => {}
            }
        }
        name
    };
    match split {
        Some(k) => (last_seg(&body[..k]), last_seg(&body[k + 1..])),
        None => (None, last_seg(body)),
    }
}

/// Scan one stripped file for impls of any name in `names` (the type and its aliases).
fn scan_file(file: &str, src: &str, names: &[String], out: &mut Scan) {
    let t = toks(&strip(src));
    let mut i = 0;
    while i < t.len() {
        // macro_rules! bodies: count those naming the type
        if is_id(t.get(i), "macro_rules") && t.get(i + 1) == Some(&Tok::P('!')) {
            let mut k = i + 2;
            while k < t.len() && t[k] != Tok::P('{') {
                k += 1;
            }
            let (end, inner) = block(&t, k);
            if inner.iter().any(|x| matches!(x, Tok::Id(n) if names.contains(n))) {
                out.macro_hits += 1;
            }
            i = end;
            continue;
        }
        if is_id(t.get(i), "struct") && matches!(t.get(i + 1), Some(Tok::Id(n)) if names.contains(n)) {
            let mut k = i + 2;
            while k < t.len() && t[k] != Tok::P('{') && t[k] != Tok::P(';') && t[k] != Tok::P('(') {
                k += 1;
            }
            if t.get(k) == Some(&Tok::P('{')) {
                let (end, inner) = block(&t, k);
                // fields at depth 0 of the body: `pub` not followed by `(`
                let mut d = 0;
                for (j, x) in inner.iter().enumerate() {
                    match x {
                        Tok::P('{') | Tok::P('(') | Tok::P('[') | Tok::P('<') => d += 1,
                        Tok::P('}') | Tok::P(')') | Tok::P(']') | Tok::P('>') => d -= 1,
                        Tok::Id(p) if p == "pub" && d == 0 && inner.get(j + 1) != Some(&Tok::P('(')) => {
                            if let Some(Tok::Id(f)) = inner.get(j + 1) {
                                out.pub_fields.push(f.clone());
                            }
                        }
                        _ => {}
                    }
                }
                i = end;
                continue;
            }
        }
        if is_id(t.get(i), "impl") {
            let mut k = i + 1;
            let mut d = 0;
            while k < t.len() {
                match t[k] {
                    Tok::P('<') => d += 1,
                    Tok::P('>') => d -= 1,
                    Tok::P('{') if d <= 0 => break,
                    Tok::P(';') if d <= 0 => break,
                    _ => {}
                }
                k += 1;
            }
            if t.get(k) != Some(&Tok::P('{')) {
                i = k;
                continue;
            }
            let (tr, ty) = header(&t[i + 1..k]);
            let (end, inner) = block(&t, k);
            if ty.as_ref().is_some_and(|n| names.contains(n)) {
                out.impls += 1;
                items(file, tr.as_deref(), &inner, out);
            } else {
                // UNAFSCONTRACT4 (SR10258), the fourth review's G2, G3, G6: an impl of ANOTHER type is a route to the
                // instance too when its header names the type (a trait impl such as `From<&UnaFS<D>> for X`: G3) or a
                // `pub fn` of it names the type in its signature (an associated fn of `Doubt` or `StagedCommit` taking
                // `&UnaFS` / `&mut UnaFS`: G2, G6). Each is listed as `<Self>::<Trait>` / `<Self>::<fn>` and must be classified.
                let ty = ty.unwrap_or_else(|| "?".into());
                if t[i + 1..k].iter().any(|x| matches!(x, Tok::Id(n) if names.contains(n))) {
                    out.traits.push((file.into(), format!("{ty}::impl {}", tr.as_deref().unwrap_or("inherent"))));
                } else {
                    for name in sig_fns(&inner, names, tr.is_some()) {
                        out.inherent.push((file.into(), format!("{ty}::{name}")));
                    }
                }
            }
            i = end;
            continue;
        }
        i += 1;
    }
}

/// UNAFSCONTRACT5 (SR10261), the fifth review's C2: the RESULT TYPES. A route past every gate need not name `UnaFS`: a
/// `pub fn` on `Doubt` that clears what decides `at_risk()` (G8), a `pub` field on it (G9). Every `pub` field of their
/// structs, every `pub fn` of their inherent impls, every fn of a trait impl for them, and `Doubt`'s derive list are
/// listed, whatever they name, and pinned in [`RESULT_API`].
const RESULT_TYPES: &[&str] = &[
    "Doubt", "Landing", "Replaced", "CommitFate", "CommitError", "Standing", "Unsettled", "StagedCommit", "OpAgain", "CommitStats", "FlipOutcome", "FileSystemError",
    // UNAFSPERMIT (SR10262): the permit and the direct drop's answer
    "RoomPermit", "DroppedVersions", "PermitFrees",
];

/// What the result-type scan found: `Type::fn`, `Type::Trait::fn`, `Type.field`, `Type#derive(..)`, and the `pub fn`s of
/// `Doubt` that take `&mut self` (never allowed).
#[derive(Default, Debug)]
struct ResultScan {
    api: Vec<String>,
    doubt_mut_self: Vec<String>,
}

fn scan_results(src: &str, out: &mut ResultScan) {
    let t = toks(&strip(src));
    let mut i = 0;
    while i < t.len() {
        if is_id(t.get(i), "struct") {
            if let Some(Tok::Id(n)) = t.get(i + 1) {
                if RESULT_TYPES.contains(&n.as_str()) {
                    let n = n.clone();
                    // the derive list: `# [ derive ( A , B ) ]` in the attributes right before `pub struct`
                    let mut b = i;
                    while b > 0 && !matches!(t[b - 1], Tok::P(';') | Tok::P('}')) {
                        b -= 1;
                    }
                    for k in b..i {
                        if is_id(t.get(k), "derive") && t.get(k + 1) == Some(&Tok::P('(')) {
                            let mut d = Vec::new();
                            let mut m = k + 2;
                            while m < i && t[m] != Tok::P(')') {
                                if let Tok::Id(x) = &t[m] {
                                    d.push(x.clone());
                                }
                                m += 1;
                            }
                            out.api.push(format!("{n}#derive({})", d.join(",")));
                        }
                    }
                    let mut k = i + 2;
                    while k < t.len() && t[k] != Tok::P('{') && t[k] != Tok::P(';') && t[k] != Tok::P('(') {
                        k += 1;
                    }
                    if t.get(k) == Some(&Tok::P('{')) {
                        let (end, inner) = block(&t, k);
                        let mut d = 0;
                        for (j, x) in inner.iter().enumerate() {
                            match x {
                                Tok::P('{') | Tok::P('(') | Tok::P('[') | Tok::P('<') => d += 1,
                                Tok::P('}') | Tok::P(')') | Tok::P(']') | Tok::P('>') => d -= 1,
                                Tok::Id(p) if p == "pub" && d == 0 && inner.get(j + 1) != Some(&Tok::P('(')) => {
                                    if let Some(Tok::Id(f)) = inner.get(j + 1) {
                                        out.api.push(format!("{n}.{f}"));
                                    }
                                }
                                _ => {}
                            }
                        }
                        i = end;
                        continue;
                    }
                }
            }
        }
        if is_id(t.get(i), "impl") {
            let mut k = i + 1;
            let mut d = 0;
            while k < t.len() {
                match t[k] {
                    Tok::P('<') => d += 1,
                    Tok::P('>') => d -= 1,
                    Tok::P('{') if d <= 0 => break,
                    Tok::P(';') if d <= 0 => break,
                    _ => {}
                }
                k += 1;
            }
            if t.get(k) != Some(&Tok::P('{')) {
                i = k;
                continue;
            }
            let (tr, ty) = header(&t[i + 1..k]);
            let (end, inner) = block(&t, k);
            if let Some(ty) = ty.filter(|n| RESULT_TYPES.contains(&n.as_str())) {
                let mut d = 0i32;
                for j in 0..inner.len() {
                    match &inner[j] {
                        Tok::P('{') => d += 1,
                        Tok::P('}') => d -= 1,
                        Tok::Id(f) if f == "fn" && d == 0 => {
                            let Some(Tok::Id(name)) = inner.get(j + 1) else { continue };
                            let mut b = j;
                            while b > 0 && matches!(&inner[b - 1], Tok::Id(q) if ["const", "async", "unsafe", "extern", "default"].contains(&q.as_str())) {
                                b -= 1;
                            }
                            match &tr {
                                Some(tn) => out.api.push(format!("{ty}::{tn}::{name}")),
                                None if b > 0 && is_id(inner.get(b - 1), "pub") => {
                                    out.api.push(format!("{ty}::{name}"));
                                    let mut m = j + 1;
                                    let mut sig = Vec::new();
                                    while m < inner.len() && inner[m] != Tok::P('{') && inner[m] != Tok::P(';') {
                                        sig.push(inner[m].clone());
                                        m += 1;
                                    }
                                    let mut_self = sig.windows(3).any(|w| w[0] == Tok::P('&') && is_id(w.get(1), "mut") && is_id(w.get(2), "self"))
                                        || sig.windows(3).any(|w| is_id(w.first(), "mut") && is_id(w.get(1), "self") && w[2] == Tok::P(':'));
                                    if ty == "Doubt" && mut_self {
                                        out.doubt_mut_self.push(name.clone());
                                    }
                                }
                                None => {}
                            }
                        }
                        _ => {}
                    }
                }
            }
            i = end;
            continue;
        }
        i += 1;
    }
}

/// UNAFSCONTRACT5 (SR10261): the result types' public surface as it stands, pinned. A name here and not in the source,
/// or in the source and not here, is red: a new `pub fn` or `pub` field on a result type is a deliberate change of this
/// table. `Doubt` has no public field, takes `&self` in every `pub fn`, and derives exactly `Debug, Clone, PartialEq, Eq`
/// (a `Default` would let a caller forge a doubt).
const RESULT_API: &[&str] = &[
    // RESULT_API_PINNED (UNAFSCONTRACT5, SR10261)
    "CommitError#derive(Debug)",
    "CommitError.cause",
    "CommitError.fate",
    "CommitStats#derive(Debug,Clone,Copy,Default,PartialEq,Eq)",
    "CommitStats.blocks_written",
    "CommitStats.commits",
    "CommitStats.held_direct",
    "CommitStats.last_commit_blocks",
    "CommitStats.slot_writes_issued",
    "CommitStats.snapshots_created",
    "CommitStats.snapshots_dropped",
    "CommitStats.versions_dropped",
    "CommitStats.versions_permitted", // UNAFSPERMIT (SR10262)
    "DroppedVersions#derive(Debug,Clone,PartialEq,Eq)",
    "DroppedVersions.data_free_change",
    "DroppedVersions.map_change",
    "DroppedVersions.removed",
    "Doubt#derive(Debug,Clone,PartialEq,Eq)",
    "Doubt::at_risk",
    "Doubt::carries_landed",
    "Doubt::damaged",
    "Doubt::ident_blocks",
    "Doubt::new_root",
    "Doubt::old",
    "Doubt::resolve",
    "Doubt::why",
    "FileSystemError::From::from",
    "OpAgain#derive(Debug,Clone,Copy,PartialEq,Eq)",
    "OpAgain.drop",
    "OpAgain::chunk",
    "PermitFrees#derive(Debug,Clone,PartialEq,Eq)",
    "PermitFrees.data_free_change",
    "PermitFrees.live",
    "PermitFrees.stale",
    "Replaced::map",
    "RoomPermit#derive(Debug,Clone,PartialEq,Eq)",
    "RoomPermit::listed",
    "RoomPermit::versions",
    "StagedCommit::blocks",
    "StagedCommit::fresh_blocks",
    "StagedCommit::node_blocks",
    "StagedCommit::write_staged",
];

fn result_api() -> ResultScan {
    let mut out = ResultScan::default();
    for (_, src) in crate_sources() {
        scan_results(&src, &mut out);
    }
    out
}

#[test]
fn result_types_have_no_unclassified_public_route() {
    let sc = result_api();
    let found: BTreeSet<String> = sc.api.iter().cloned().collect();
    assert_eq!(found.len(), sc.api.len(), "a result-type entry twice: {:?}", sc.api);
    let table: BTreeSet<String> = RESULT_API.iter().map(|s| s.to_string()).collect();
    let missing: Vec<_> = found.difference(&table).collect();
    let stale: Vec<_> = table.difference(&found).collect();
    eprintln!("[api] result types: {} entries: {found:?}", found.len());
    assert!(missing.is_empty(), "public routes on result types that are not pinned (a pub fn or pub field on Doubt & co. is a route past every gate): {missing:?}");
    assert!(stale.is_empty(), "pinned result-type entries that are not in the source: {stale:?}");
    assert!(sc.doubt_mut_self.is_empty(), "a pub fn on Doubt takes &mut self: {:?}", sc.doubt_mut_self);
    assert!(found.contains("Doubt#derive(Debug,Clone,PartialEq,Eq)"), "Doubt's derive list moved");
    assert!(!found.iter().any(|e| e.starts_with("Doubt.")), "a pub field on Doubt");
}

/// `(index after the block's closing brace, the tokens inside)` for the block opening at `t[open]`.
fn block(t: &[Tok], open: usize) -> (usize, Vec<Tok>) {
    let mut d = 0;
    let mut k = open;
    while k < t.len() {
        match t[k] {
            Tok::P('{') => d += 1,
            Tok::P('}') => {
                d -= 1;
                if d == 0 {
                    return (k + 1, t[open + 1..k].to_vec());
                }
            }
            _ => {}
        }
        k += 1;
    }
    (t.len(), t[(open + 1).min(t.len())..].to_vec())
}

/// The fns at depth 0 of an impl body: inherent -> exactly `pub` (not `pub(...)`) then qualifiers then `fn`; trait -> every fn.
fn items(file: &str, tr: Option<&str>, inner: &[Tok], out: &mut Scan) {
    let mut d = 0;
    for (j, x) in inner.iter().enumerate() {
        match x {
            Tok::P('{') => d += 1,
            Tok::P('}') => d -= 1,
            Tok::Id(f) if f == "fn" && d == 0 => {
                let Some(Tok::Id(name)) = inner.get(j + 1) else { continue };
                match tr {
                    Some(tn) => out.traits.push((file.into(), format!("{tn}::{name}"))),
                    None => {
                        // walk back over qualifiers: const async unsafe extern "abi"(blanked) default
                        let mut b = j;
                        while b > 0 && matches!(&inner[b - 1], Tok::Id(q) if ["const", "async", "unsafe", "extern", "default"].contains(&q.as_str())) {
                            b -= 1;
                        }
                        if b > 0 && is_id(inner.get(b - 1), "pub") {
                            out.inherent.push((file.into(), name.clone()));
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// UNAFSCONTRACT4 (SR10258): the fns at depth 0 of an impl body whose signature (name to body) names the type: in an
/// inherent impl only `pub` ones, in a trait impl every one (a trait method is as public as the trait).
fn sig_fns(inner: &[Tok], names: &[String], trait_impl: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut d = 0i32;
    for j in 0..inner.len() {
        match &inner[j] {
            Tok::P('{') => d += 1,
            Tok::P('}') => d -= 1,
            Tok::Id(f) if f == "fn" && d == 0 => {
                let mut b = j;
                while b > 0 && matches!(&inner[b - 1], Tok::Id(q) if ["const", "async", "unsafe", "extern", "default"].contains(&q.as_str())) {
                    b -= 1;
                }
                if !trait_impl && !(b > 0 && is_id(inner.get(b - 1), "pub")) {
                    continue;
                }
                let Some(Tok::Id(name)) = inner.get(j + 1) else { continue };
                let mut k = j + 1;
                let mut hit = false;
                while k < inner.len() && inner[k] != Tok::P('{') && inner[k] != Tok::P(';') {
                    if matches!(&inner[k], Tok::Id(x) if names.contains(x)) {
                        hit = true;
                    }
                    k += 1;
                }
                if hit {
                    out.push(name.clone());
                }
            }
            _ => {}
        }
    }
    out
}

/// Every `type X = UnaFS<...>` alias in the sources (with `UnaFS` itself).
fn type_names(srcs: &[(String, String)]) -> Vec<String> {
    let mut names = vec!["UnaFS".to_string()];
    for (_, src) in srcs {
        let t = toks(&strip(src));
        for i in 0..t.len() {
            if is_id(t.get(i), "type") {
                if let (Some(Tok::Id(alias)), Some(Tok::P('='))) = (t.get(i + 1), t.get(i + 2)) {
                    let mut k = i + 3;
                    let mut last = None;
                    while k < t.len() && t[k] != Tok::P(';') && t[k] != Tok::P('<') {
                        if let Tok::Id(x) = &t[k] {
                            last = Some(x.clone());
                        }
                        k += 1;
                    }
                    if last.as_deref() == Some("UnaFS") {
                        names.push(alias.clone());
                    }
                }
            }
        }
    }
    names
}

/// Free `pub fn`s (depth 0 of a file) whose signature names the type.
fn free_fns(src: &str, names: &[String]) -> Vec<String> {
    let t = toks(&strip(src));
    let mut out = Vec::new();
    let mut d = 0i32;
    for i in 0..t.len() {
        match &t[i] {
            Tok::P('{') => d += 1,
            Tok::P('}') => d -= 1,
            Tok::Id(f) if f == "fn" && d == 0 => {
                let mut b = i;
                while b > 0 && matches!(&t[b - 1], Tok::Id(q) if ["const", "async", "unsafe", "extern"].contains(&q.as_str())) {
                    b -= 1;
                }
                if !(b > 0 && is_id(t.get(b - 1), "pub")) {
                    continue;
                }
                let Some(Tok::Id(name)) = t.get(i + 1) else { continue };
                let mut k = i + 1;
                let mut hit = false;
                while k < t.len() && t[k] != Tok::P('{') && t[k] != Tok::P(';') {
                    if matches!(&t[k], Tok::Id(x) if names.contains(x)) {
                        hit = true;
                    }
                    k += 1;
                }
                if hit {
                    out.push(format!("free::{name}"));
                }
            }
            _ => {}
        }
    }
    out
}

/// Scan a set of sources the way the gate scans `src/`.
fn scan(srcs: &[(String, String)]) -> (Scan, Vec<String>) {
    let names = type_names(srcs);
    let mut out = Scan::default();
    let mut free = Vec::new();
    for (f, src) in srcs {
        scan_file(f, src, &names, &mut out);
        free.extend(free_fns(src, &names));
    }
    (out, free)
}

fn crate_sources() -> Vec<(String, String)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut v = Vec::new();
    let mut stack = vec![dir];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                v.push((p.display().to_string(), std::fs::read_to_string(&p).unwrap()));
            }
        }
    }
    v.sort();
    v
}

/// Every public entry point of the type, derived from every source file.
fn public_fns() -> BTreeSet<String> {
    let srcs = crate_sources();
    let (sc, free) = scan(&srcs);
    assert!(sc.impls >= 8, "the scanner found {} impls of UnaFS (control: six inherent, Drop, BandyMember)", sc.impls);
    assert!(sc.pub_fields.is_empty(), "public fields of UnaFS (routes past every gate): {:?}", sc.pub_fields);
    assert_eq!(sc.macro_hits, 0, "a macro_rules! body names UnaFS: the scanner cannot see what it expands to");
    let mut out = BTreeSet::new();
    for (f, name) in sc.inherent.iter().chain(sc.traits.iter()) {
        assert!(out.insert(name.clone()), "{name} twice (second in {f})");
    }
    for name in free {
        assert!(out.insert(name.clone()), "{name} twice");
    }
    out
}

#[test]
fn every_public_fn_is_classified() {
    let src = public_fns();
    let table: BTreeSet<String> = CLASSES.iter().map(|(n, _)| n.to_string()).collect();
    assert_eq!(table.len(), CLASSES.len(), "a name is classified twice");
    let missing: Vec<_> = src.difference(&table).collect();
    let stale: Vec<_> = table.difference(&src).collect();
    assert!(missing.is_empty(), "public UnaFS fns with no class (gate them and classify them): {missing:?}");
    assert!(stale.is_empty(), "classified fns that are not in the source: {stale:?}");
    for f in FORBIDDEN {
        assert!(!src.contains(*f), "{f} must not exist on UnaFS (UNAFSCONTRACT3 D1)");
    }
    let mut counts = BTreeMap::new();
    for (_, c) in CLASSES {
        *counts.entry(*c).or_insert(0usize) += 1;
    }
    for (c, n) in PINNED {
        assert_eq!(counts.get(c).copied().unwrap_or(0), *n, "{c:?}: the pinned count moved");
    }
    eprintln!("[api] {} public fns: {counts:?}", src.len());
}

// ---------------------------------------------------------------- the instances

/// The scene volume and its doc.txt id.
fn scene_doc() -> (Scene, u64) {
    let sc = scene(Some(&pattern(21, 3 * BLK + 100)));
    let id = sc.old.as_ref().unwrap().0;
    (sc, id)
}

/// A Poisoned instance (a failed replace whose unwind could not reload), the device then healthy.
fn poisoned(sc: &Scene, id: u64) -> UnaFS<Dev> {
    let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
    fs.set_versioning(true);
    let w0 = fs.test_device_mut().writes;
    fs.test_device_mut().fault = Some((w0, Mode::ErrBefore));
    fs.test_device_mut().arm_read_fail = 1_000;
    assert!(matches!(fs.replace_data(id, &pattern(5, 2 * BLK), true), Replaced::NotLanded { .. }));
    assert_eq!(fs.standing(), Standing::Poisoned);
    fs.test_device_mut().revive();
    fs
}

/// An Unknown instance (the replace's slot write refused, the read-back failed), the device then healthy.
fn unknown(sc: &Scene, id: u64) -> UnaFS<Dev> {
    let mut probe = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
    probe.set_versioning(true);
    probe.test_device_mut().writes = 0;
    assert!(matches!(probe.replace_data(id, &pattern(5, 2 * BLK), true), Replaced::Landed(())));
    let k = probe.test_device_mut().slot_writes[0];
    let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
    fs.set_versioning(true);
    fs.test_device_mut().writes = 0;
    fs.test_device_mut().fault = Some((k, Mode::ErrBefore));
    fs.test_device_mut().arm_read_fail = 1;
    assert!(matches!(fs.replace_data(id, &pattern(5, 2 * BLK), true), Replaced::Unknown { .. }));
    assert_eq!(fs.standing(), Standing::Unknown);
    fs.test_device_mut().revive();
    fs
}

type MutOp = Box<dyn Fn(&mut UnaFS<Dev>) -> Result<(), String>>;

fn mr<T: std::fmt::Debug>(r: Result<T, FileSystemError>) -> Result<(), String> {
    match r {
        Err(FileSystemError::MustRemount) => Ok(()),
        o => Err(format!("{o:?}")),
    }
}

fn refused<T: std::fmt::Debug>(r: Result<T, CommitError>) -> Result<(), String> {
    match r {
        Err(CommitError { cause: FileSystemError::MustRemount, fate: CommitFate::Refused }) => Ok(()),
        o => Err(format!("{o:?}")),
    }
}

fn mutations(sc: &Scene, id: u64, ver: u64) -> Vec<(&'static str, MutOp)> {
    let root = sc.root;
    // A StagedCommit from a Settled instance (flip must refuse before it looks at it).
    let staged = {
        let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
        fs.set_autocommit(false);
        fs.create_file(root, "staged.txt".into()).unwrap();
        std::rc::Rc::new(fs.stage().unwrap().unwrap())
    };
    let (s1, s2) = (staged.clone(), staged.clone());
    vec![
        ("set_key_slot", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.set_key_slot(test_slot())))),
        ("replace_key_slot", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.replace_key_slot(test_slot())))),
        ("commit", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.commit()))),
        ("commit_answer", Box::new(|fs: &mut UnaFS<Dev>| refused(fs.commit_answer()))),
        ("stage", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.stage().map(|s| s.is_some())))),
        ("stage_answer", Box::new(|fs: &mut UnaFS<Dev>| refused(fs.stage_answer().map(|s| s.is_some())))),
        ("flip", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.flip(&s1)))),
        ("flip_answer", Box::new(move |fs: &mut UnaFS<Dev>| refused(fs.flip_answer(&s2)))),
        ("sync_metadata", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.sync_metadata()))),
        ("relink", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.relink(id, root, DOC)))),
        ("create_inode", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.create_inode(BTreeMap::new())))),
        ("write_data", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.write_data(id, 0, b"x")))),
        ("truncate_data", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.truncate_data(id, 1)))),
        ("replace_data", Box::new(move |fs: &mut UnaFS<Dev>| match fs.replace_data(id, b"x", true) {
            Replaced::NotLanded { cause: FileSystemError::MustRemount, unwound: false } => Ok(()),
            o => Err(format!("{o:?}")),
        })),
        ("replace_fresh", Box::new(move |fs: &mut UnaFS<Dev>| match fs.replace_fresh(root, DOC, &new_attrs(), b"x") {
            Replaced::NotLanded { cause: FileSystemError::MustRemount, unwound: false } => Ok(()),
            o => Err(format!("{o:?}")),
        })),
        ("versions_hand_over", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.versions_hand_over(id, id + 1)))),
        ("rename_over", Box::new(move |fs: &mut UnaFS<Dev>| match fs.rename_over(root, "other.txt", root, DOC, true, &[]) {
            Replaced::NotLanded { cause: FileSystemError::MustRemount, unwound: false } => Ok(()),
            o => Err(format!("{o:?}")),
        })),
        ("mkdir", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.mkdir(root, "nd".into())))),
        ("create_file", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.create_file(root, "n".into())))),
        ("create_files_batch", Box::new(move |fs: &mut UnaFS<Dev>| {
            mr(fs.create_files_batch(root, vec![unafs::BatchFile { name: "bf".into(), data: vec![1], attributes: BTreeMap::new() }]))
        })),
        ("set_attribute", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.set_attribute(id, "k".into(), s("v"))))),
        ("unlink", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.unlink(root, DOC)))),
        ("rmdir", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.rmdir(root, "dir")))),
        ("rename", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.rename(root, DOC, root, "z.txt")))),
        ("remove_attribute", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.remove_attribute(id, "note")))),
        ("snapshot_create", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.snapshot_create("s".into(), "c".into(), 1)))),
        ("snapshot_drop", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.snapshot_drop(999)))),
        ("snapshot_drop_enqueue", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.snapshot_drop_enqueue(999)))),
        ("reclaim_enqueue", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.reclaim_enqueue(unafs::ReclaimEntry { generation: 1, blocks: vec![] })))),
        ("reclaim_drain", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.reclaim_drain()))),
        ("set_stamps", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.set_stamps(id, Default::default(), Default::default(), Default::default())))),
        ("set_times", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.set_times(id, 1, 2, 3)))),
        ("grow", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.grow(VOL + 64)))),
        ("grow_interrupted_before_superblock", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.grow_interrupted_before_superblock(VOL + 64)))),
        ("migrate_interrupted_before_superblock", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.migrate_interrupted_before_superblock()))),
        ("restore_version", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.restore_version(ver, 0)))),
        // UNAFSPERMIT (SR10262): the scope answers Ok(the op's answer); the op inside is refused before any I/O.
        ("with_room_permit", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.with_room_permit(unafs::RoomPermit::versions([(ver, 1)]), |fs| fs.write_data(id, 0, b"x")).and_then(|r| r)))),
        ("drop_versions", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.drop_versions(unafs::RoomPermit::versions([(ver, 1)]))))),
        ("name_index_build_step", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.name_index_build_step(0, 8)))),
        ("name_index_mark", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.name_index_mark()))),
        ("reindex_names", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.reindex_names()))),
        ("name_index_drop", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.name_index_drop()))),
        ("fsck", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.fsck(true)))),
        ("recover", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.recover()))),
    ]
}

/// A plaintext key slot (`cipher = 0`), made once (Argon2id is slow) and cloned.
fn test_slot() -> unafs::KeySlot {
    use std::sync::OnceLock;
    static SLOT: OnceLock<unafs::KeySlot> = OnceLock::new();
    SLOT.get_or_init(|| {
        let mut n = 0u8;
        let mut rng = |b: &mut [u8]| {
            for x in b {
                n = n.wrapping_add(1);
                *x = n;
            }
        };
        unafs::KeySlot::seal(b"pw", unafs::KdfParams::FLOOR, &mut rng).expect("slot").0
    })
    .clone()
}

type ReadOp = Box<dyn Fn(&mut UnaFS<Dev>) -> String>;

fn reads(sc: &Scene, id: u64, ver: u64) -> Vec<(&'static str, ReadOp)> {
    let root = sc.root;
    vec![
        ("read_inode", Box::new(move |fs: &mut UnaFS<Dev>| format!("{:?}", fs.read_inode(id)))),
        ("read_data", Box::new(move |fs: &mut UnaFS<Dev>| format!("{:?}", fs.read_data(id, 0, 1 << 20)))),
        ("ls", Box::new(move |fs: &mut UnaFS<Dev>| format!("{:?}", fs.ls(root)))),
        ("ls_visit", Box::new(move |fs: &mut UnaFS<Dev>| {
            let mut out = Vec::new();
            let r = fs.ls_visit(root, |n, k| {
                out.push((n.to_string(), k));
                false
            });
            format!("{r:?} {out:?}")
        })),
        ("resolve_path", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.resolve_path("/doc.txt")))),
        ("child_of", Box::new(move |fs: &mut UnaFS<Dev>| format!("{:?} {:?}", fs.child_of(root, "doc.txt"), fs.child_of(root, "none")))),
        ("get_attribute", Box::new(move |fs: &mut UnaFS<Dev>| format!("{:?}", fs.get_attribute(id, "owner")))),
        ("snapshot_index", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.snapshot_index()))),
        ("open_snapshot", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.open_snapshot(1).map(|v| v.generation())))),
        ("reclaim_queue", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.reclaim_queue()))),
        ("query_limited", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.query_limited("owner == \"alice\"", 9)))),
        ("ls_visit", Box::new(move |fs: &mut UnaFS<Dev>| {
            let mut seen = Vec::new();
            let r = fs.ls_visit(root, |n, k| {
                seen.push((n.to_string(), k));
                true
            });
            format!("{r:?} {seen:?}")
        })),
        ("query", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.query("owner == \"alice\"")))),
        ("query_limited", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.query_limited("owner == \"alice\"", 8)))),
        ("query_inodes", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.query_inodes("owner == \"alice\"")))),
        ("catalog_record", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.catalog_record()))),
        ("path_of", Box::new(move |fs: &mut UnaFS<Dev>| format!("{:?}", fs.path_of(id)))),
        ("stat", Box::new(move |fs: &mut UnaFS<Dev>| format!("{:?}", fs.stat(id)))),
        ("version_ledger", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.version_ledger().map(|l| l.kept())))),
        ("versions", Box::new(move |fs: &mut UnaFS<Dev>| format!("{:?}", fs.versions(ver)))),
        ("read_version", Box::new(move |fs: &mut UnaFS<Dev>| format!("{:?}", fs.read_version(ver, 0, 0, 1 << 20)))),
        ("version_census", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.version_census()))),
        ("rename_over_room", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.rename_over_room(unafs::superblock::ROOT_INODE_ID, DOC, unafs::superblock::ROOT_INODE_ID, "room", &[])))),
        ("replace_fresh_room", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.replace_fresh_room(unafs::superblock::ROOT_INODE_ID, "room", &Default::default(), 4096)))),
        ("permit_frees", Box::new(move |fs: &mut UnaFS<Dev>| format!("{:?}", fs.permit_frees(&unafs::RoomPermit::versions([(ver, 1), (ver, 2)]))))),
        ("snapshot_blocks", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.snapshot_index().map(|v| v.first().map(|e| e.generation)).and_then(|g| fs.snapshot_blocks(g.unwrap_or(1)))))),
        ("name_index_ready", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.name_index_ready()))),
        ("name_index_count", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.name_index_count()))),
        ("name_index_check", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.name_index_check()))),
        ("find_names", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.find_names("doc", 8)))),
        ("name_ids", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.name_ids("doc")))),
        ("name_hits", Box::new(move |fs: &mut UnaFS<Dev>| {
            let mut out = Default::default();
            format!("{:?} {:?}", fs.name_hits(&[id], "doc", 8, &mut out, &mut |_, _, _| true), out)
        })),
        ("is_dirty", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.is_dirty()))),
        ("read_block_raw", Box::new(|fs: &mut UnaFS<Dev>| {
            let mut b = vec![0u8; BLK];
            format!("{:?}", fs.read_block_raw(unafs::root::ROOT_BLOCK, &mut b).map(|_| b[..64].to_vec()))
        })),
        ("fsck(false)", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.fsck(false)))),
    ]
}

#[test]
fn every_mutating_entry_point_refuses_on_a_non_settled_instance_before_any_io() {
    let (sc, id) = scene_doc();
    let ver = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap().resolve_path("/ver.txt").unwrap();
    let ops = mutations(&sc, id, ver);
    let mutate: BTreeSet<&str> = CLASSES.iter().filter(|(_, c)| *c == Mutate).map(|(n, _)| *n).collect();
    let tested: BTreeSet<&str> = ops.iter().map(|(n, _)| *n).collect();
    assert_eq!(mutate, tested, "every Mutate entry point has its call here");
    let mut bad = Vec::new();
    let mut runs = 0;
    for kind in ["Poisoned", "Unknown"] {
        for autocommit in [true, false] {
            for (name, op) in &ops {
                let mut fs = if kind == "Poisoned" { poisoned(&sc, id) } else { unknown(&sc, id) };
                fs.set_autocommit(autocommit);
                let (w0, r0) = (fs.test_device_mut().writes, fs.test_device_mut().reads);
                let r = op(&mut fs);
                let (w, rd) = (fs.test_device_mut().writes - w0, fs.test_device_mut().reads - r0);
                runs += 1;
                if r.is_err() || w != 0 || rd != 0 {
                    bad.push(format!("{kind} autocommit={autocommit} {name}: {r:?} writes={w} reads={rd}"));
                }
                assert_ne!(fs.standing(), Standing::Settled, "{name} cleared the standing");
            }
        }
    }
    eprintln!("[api] mutate: {runs} calls, {} wrong", bad.len());
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The kernel's one shared mount is reloaded where another owner would mount again: the standing ends as a new mount's does.
#[test]
fn a_reload_of_a_non_settled_instance_is_a_new_mount() {
    let (sc, id) = scene_doc();
    for kind in ["Poisoned", "Unknown"] {
        let mut fs = if kind == "Poisoned" { poisoned(&sc, id) } else { unknown(&sc, id) };
        let medium = fs.test_device_mut().medium();
        *fs.test_device_mut() = medium;
        let w0 = fs.test_device_mut().writes;
        fs.reload().unwrap();
        assert_eq!(fs.standing(), Standing::Settled, "{kind}");
        assert_eq!(fs.test_device_mut().writes, w0, "{kind}: a reload writes nothing");
        let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
        assert_eq!(fs.root_generation(), m.root_generation(), "{kind}");
        assert_eq!(format!("{:?}", fs.read_data(id, 0, 1 << 20)), format!("{:?}", m.read_data(id, 0, 1 << 20)), "{kind}");
        fs.write_data(id, 0, b"after").unwrap();
        let mut again = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
        assert_eq!(again.read_data(id, 0, 5).unwrap(), b"after", "{kind}: a change after the reload lands");
        assert!(again.fsck(false).unwrap().is_clean(), "{kind}");
    }
}

#[test]
fn every_read_on_a_non_settled_instance_answers_the_committed_tree() {
    let (sc, id) = scene_doc();
    let ver = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap().resolve_path("/ver.txt").unwrap();
    let ops = reads(&sc, id, ver);
    let read: BTreeSet<&str> = CLASSES.iter().filter(|(_, c)| *c == Read).map(|(n, _)| *n).collect();
    let tested: BTreeSet<&str> = ops.iter().map(|(n, _)| *n).filter(|n| *n != "fsck(false)").collect();
    assert_eq!(read, tested, "every Read entry point has its call here");
    let mut bad = Vec::new();
    let mut runs = 0;
    for kind in ["Poisoned", "Unknown"] {
        for (name, op) in &ops {
            let mut fs = if kind == "Poisoned" { poisoned(&sc, id) } else { unknown(&sc, id) };
            let w0 = fs.test_device_mut().writes;
            let here = op(&mut fs);
            let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
            let there = op(&mut m);
            runs += 1;
            if here != there || fs.test_device_mut().writes != w0 {
                bad.push(format!("{kind} {name}: instance {here} / new mount {there} / writes {}", fs.test_device_mut().writes - w0));
            }
            // A device that cannot be read: MustRemount, never RAM bytes.
            let mut fs = if kind == "Poisoned" { poisoned(&sc, id) } else { unknown(&sc, id) };
            fs.test_device_mut().dead = true;
            let stopped = op(&mut fs);
            if !stopped.contains("MustRemount") {
                bad.push(format!("{kind} {name} on a stopped device: {stopped}"));
            }
        }
    }
    eprintln!("[api] read: {runs} calls (and as many on a stopped device), {} wrong", bad.len());
    assert!(bad.is_empty(), "{bad:#?}");
}

// ---------------------------------------------------------------- UNAFSCONTRACT3 (SR10250): the scanner itself

/// The shapes the SR10246 line matcher missed, each with one mutating `pub` function the scanner must find, and a
/// `pub(crate)` control it must not.
#[test]
fn the_scanner_finds_every_impl_shape() {
    let shapes: &[(&str, &str, &str)] = &[
        ("bounds", "impl<D: BlockDevice + Clone> UnaFS<D> { pub fn planted_a(&mut self) {} }", "planted_a"),
        ("where", "impl<D> UnaFS<D>\nwhere\n    D: BlockDevice,\n{\n    pub fn planted_b(&mut self) {}\n}", "planted_b"),
        ("unsafe", "impl<D: BlockDevice> UnaFS<D> {\n    pub unsafe fn planted_c(&mut self) {}\n}", "planted_c"),
        ("const", "impl<D: BlockDevice> UnaFS<D> {\n    pub const fn planted_d(&self) -> u64 { 0 }\n}", "planted_d"),
        ("extern", "impl<D: BlockDevice> UnaFS<D> {\n    pub extern \"C\" fn planted_e(&mut self) {}\n}", "planted_e"),
        ("alias", "pub type Vol = UnaFS<MemDevice>;\nimpl Vol { pub fn planted_f(&mut self) {} }", "planted_f"),
        ("path", "impl<D: BlockDevice> crate::fs::UnaFS<D> { pub fn planted_g(&mut self) {} }", "planted_g"),
        ("lifetime", "impl<'a, D: BlockDevice + 'a> UnaFS<D> { pub fn planted_h(&mut self, c: char) { let _ = 'x'; let _ = '{'; } }", "planted_h"),
        ("comment+string", "/* nested /* } */ */ impl<D: BlockDevice> UnaFS<D> { // }\n pub fn planted_i(&mut self) { let _ = \"}\"; let _ = r#\"}\"#; } }", "planted_i"),
        ("return impl", "impl<D: BlockDevice> UnaFS<D> { pub fn planted_j(&self) -> impl Iterator<Item = u64> + '_ { core::iter::empty() } }", "planted_j"),
        ("trait", "impl<D: BlockDevice> core::fmt::Debug for UnaFS<D> { fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result { Ok(()) } }", "Debug::fmt"),
        ("free", "pub fn planted_k<D: BlockDevice>(fs: &mut UnaFS<D>) {}", "free::planted_k"),
        // UNAFSCONTRACT4 (SR10258): the fourth review's plants G2, G3, G6 — routes through impls of other types.
        ("G2 assoc fn of another type", "impl Doubt { pub fn of<D: BlockDevice>(fs: &UnaFS<D>) -> Option<Doubt> { None } }", "Doubt::of"),
        ("G3 trait impl for another type", "impl<D: BlockDevice> From<&UnaFS<D>> for Option<Doubt> { fn from(fs: &UnaFS<D>) -> Self { None } }", "Option::impl From"),
        ("G6 method on StagedCommit", "impl StagedCommit { pub fn force_flip<D: BlockDevice>(&self, fs: &mut UnaFS<D>) {} }", "StagedCommit::force_flip"),
    ];
    // UNAFSCONTRACT5 (SR10261): the fifth review's G8 and G9 — routes on a result type that never name UnaFS.
    let mut rs = ResultScan::default();
    scan_results("impl Doubt { pub fn forget_risk(&mut self) { self.write_failed = false; self.carried = None; self.why = None; } }", &mut rs);
    assert!(rs.api.contains(&"Doubt::forget_risk".to_string()) && rs.doubt_mut_self == vec!["forget_risk".to_string()], "G8 missed: {rs:?}");
    let mut rs = ResultScan::default();
    scan_results("#[derive(Debug, Clone, PartialEq, Eq)]\npub struct Doubt { old: RootRecord, pub carried: Option<Vec<u8>>, why: Option<Unsettled> }", &mut rs);
    assert!(rs.api.contains(&"Doubt.carried".to_string()) && rs.api.contains(&"Doubt#derive(Debug,Clone,PartialEq,Eq)".to_string()), "G9 missed: {rs:?}");
    let mut rs = ResultScan::default();
    scan_results("#[derive(Debug, Clone, Default)]\npub struct Doubt { old: RootRecord }", &mut rs);
    assert!(rs.api.contains(&"Doubt#derive(Debug,Clone,Default)".to_string()), "derive Default missed: {rs:?}");
    // UNAFSPERMIT (SR10262): a permit's list made public (a caller could widen a permit after it was granted), and a
    // `Default` permit, are caught and not in RESULT_API.
    let mut rs = ResultScan::default();
    scan_results("#[derive(Debug, Clone, Default)]\npub struct RoomPermit { pub versions: Vec<(u64, u64)> }\nimpl RoomPermit { pub fn push(&mut self, p: (u64, u64)) {} }", &mut rs);
    for e in ["RoomPermit.versions", "RoomPermit#derive(Debug,Clone,Default)", "RoomPermit::push"] {
        assert!(rs.api.contains(&e.to_string()) && !RESULT_API.contains(&e), "permit plant missed: {e} {rs:?}");
    }
    for (shape, src, want) in shapes {
        let srcs = vec![("planted.rs".to_string(), src.to_string())];
        let (sc, free) = scan(&srcs);
        let found: BTreeSet<String> = sc.inherent.iter().chain(sc.traits.iter()).map(|(_, n)| n.clone()).chain(free).collect();
        assert!(found.contains(*want), "{shape}: the scanner missed {want}: {found:?}");
    }
    // controls: pub(crate) and a field
    let srcs = vec![("c.rs".to_string(), "impl<D: BlockDevice> UnaFS<D> { pub(crate) fn hidden(&mut self) {} fn private(&self) {} }".to_string())];
    let (sc, _) = scan(&srcs);
    assert!(sc.inherent.is_empty(), "pub(crate) / private counted: {:?}", sc.inherent);
    let srcs = vec![("f.rs".to_string(), "pub struct UnaFS<D: BlockDevice> { pub(crate) device: D, pub superblock: Superblock, x: Vec<(u64, Vec<u8>)> }".to_string())];
    let (sc, _) = scan(&srcs);
    assert_eq!(sc.pub_fields, vec!["superblock".to_string()]);
    let srcs = vec![("m.rs".to_string(), "macro_rules! m { () => { impl<D: BlockDevice> UnaFS<D> { pub fn x(&self) {} } } }".to_string())];
    let (sc, _) = scan(&srcs);
    assert_eq!(sc.macro_hits, 1);
    eprintln!("[api] scanner: {} planted shapes found, pub(crate)/private/field/macro controls hold", shapes.len());
}

/// The ungated mutable device exists only under the non-default `test-device` feature.
#[test]
fn test_device_mut_is_behind_a_non_default_feature() {
    let fs = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/fs.rs")).unwrap();
    let at = fs.find("pub fn test_device_mut").expect("test_device_mut");
    let before: Vec<&str> = fs[..at].lines().rev().take(3).collect();
    assert!(before.iter().any(|l| l.trim() == "#[cfg(feature = \"test-device\")]"), "test_device_mut must sit under the feature: {before:?}");
    for f in ["pub fn test_device_mut", "pub fn test_identity_cap"] {
        let at = fs.find(f).expect(f);
        let before: Vec<&str> = fs[..at].lines().rev().take(4).collect();
        assert!(before.iter().any(|l| l.trim() == "#[cfg(feature = \"test-device\")]"), "{f} must sit under the feature: {before:?}");
    }
    let toml = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    let reach = feature_closure(&toml, "default");
    assert!(!reach.contains("test-device"), "test-device is reachable from the default features: {reach:?}");
    // UNAFSCONTRACT4 (SR10258), the fourth review's G5: the gate reads the CLOSURE (a feature that lists another), not the
    // `default` line alone. Control: a planted `std = [.., "test-device"]` must be caught.
    let planted = toml.replacen("std = [", "std = [\n    \"test-device\",", 1);
    assert!(feature_closure(&planted, "default").contains("test-device"), "the closure misses a feature enabled through std");
    // No other manifest in the repository turns it on (only this crate's own dev-dependency).
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
    let mut hits = Vec::new();
    let mut stack = vec![repo.clone()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let n = e.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if !(n.starts_with('.') || n == "target" || n.starts_with("target-") || n == "node_modules") {
                    stack.push(p);
                }
            } else if n == "Cargo.toml" {
                let t = std::fs::read_to_string(&p).unwrap_or_default();
                if t.contains("test-device") && p.canonicalize().ok() != std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml").canonicalize().ok() {
                    hits.push(p.display().to_string());
                }
            }
        }
    }
    assert!(hits.is_empty(), "manifests that name test-device: {hits:?}");
}

/// UNAFSCONTRACT4 (SR10258): every feature `root` enables, transitively, from the `[features]` table of `toml`
/// (`dep:` entries and `crate/feature` entries are not features of this crate and are skipped).
fn feature_closure(toml: &str, root: &str) -> BTreeSet<String> {
    let mut table: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut in_features = false;
    let mut cur: Option<(String, String)> = None;
    for line in toml.lines() {
        let l = line.split('#').next().unwrap_or("").trim();
        if l.starts_with('[') && cur.is_none() {
            in_features = l == "[features]";
            continue;
        }
        if !in_features {
            continue;
        }
        if let Some((name, acc)) = cur.as_mut() {
            acc.push_str(l);
            if l.contains(']') {
                let (n, a) = (name.clone(), acc.clone());
                table.insert(n, list_of(&a));
                cur = None;
            }
            continue;
        }
        if let Some((k, v)) = l.split_once('=') {
            let (k, v) = (k.trim().to_string(), v.trim().to_string());
            if v.contains(']') {
                table.insert(k, list_of(&v));
            } else {
                cur = Some((k, v));
            }
        }
    }
    let mut seen = BTreeSet::new();
    let mut stack = vec![root.to_string()];
    while let Some(f) = stack.pop() {
        if !seen.insert(f.clone()) {
            continue;
        }
        for g in table.get(&f).cloned().unwrap_or_default() {
            if !g.starts_with("dep:") && !g.contains('/') {
                stack.push(g);
            }
        }
    }
    seen
}

fn list_of(v: &str) -> Vec<String> {
    v.trim_matches(|c| c == '[' || c == ']').split(',').map(|x| x.trim().trim_matches('"').to_string()).filter(|x| !x.is_empty()).collect()
}
