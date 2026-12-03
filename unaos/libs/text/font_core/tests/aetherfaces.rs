// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// AETHERFACES (LEDGER SR10252): the ONE role table (`font_core::ui::FACES`) and the ONE generic-family table
// (`font_core::ui::Generic`, `role_of_family_list`, `Engine::draw_role`), held to the repo they describe.

use font_core::ui::{
    sfnt_whole, face_row, named_family_role, primary_row, role_of_family_list, vendored_dir, Engine, Generic, Role, FACES, GENERICS, STANDARD_ROLE,
};
use font_core::Font;
use std::path::PathBuf;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../..")
}

fn pins() -> String {
    std::fs::read_to_string(repo().join("unaos/firmware/fonts.pins")).unwrap()
}

/// Every vendored row's file is in the repo at `fonts/<dir>/<file>` with its LICENSE and a fonts.pins row, parses, and
/// carries the variable axes the table's comment claims; every repo face is a vendored row (nothing vendored is unused).
#[test]
fn role_table_vendored_rows_are_the_repo() {
    let pins = pins();
    let mut vendored = 0;
    for row in FACES {
        let Some(dir) = vendored_dir(row) else { continue };
        vendored += 1;
        let f = repo().join("fonts").join(dir).join(row.0);
        assert!(f.is_file(), "{} not at {}", row.1, f.display());
        assert!(repo().join("fonts").join(dir).join("LICENSE").is_file(), "{} has no LICENSE", row.1);
        assert!(pins.lines().any(|l| l.split_whitespace().next() == Some(row.0)), "{} has no fonts.pins row", row.0);
        let bytes = std::fs::read(&f).unwrap();
        let font = Font::parse(&bytes).unwrap();
        assert!(font.has_axis(*b"wght"), "{} is not variable in wght", row.1);
    }
    assert_eq!(vendored, 3, "Inter, JetBrains Mono, Noto Sans");
    let on_disk: Vec<String> = std::fs::read_dir(repo().join("fonts"))
        .unwrap()
        .flat_map(|d| std::fs::read_dir(d.unwrap().path()).unwrap())
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".ttf") || n.ends_with(".otf") || n.ends_with(".ttc"))
        .collect();
    for n in &on_disk {
        assert!(FACES.iter().any(|r| r.0 == n && vendored_dir(r).is_some()), "{n} is vendored but no row uses it");
    }
}

/// The roles each row fills; the script rows are optional (not vendored); no DejaVu row; wire names unique.
#[test]
fn role_table_roles() {
    assert_eq!(primary_row(Role::Sans).map(|r| r.1), Some("inter"));
    assert_eq!(primary_row(Role::Mono).map(|r| r.1), Some("jetbrains-mono"));
    assert_eq!(primary_row(Role::Fallback).map(|r| r.1), Some("noto-sans"));
    assert_eq!(primary_row(Role::Serif), None, "no serif face is vendored (AETHERFACES-SERIF owed)");
    for r in FACES.iter().filter(|r| r.2 == Role::Script) {
        assert_eq!(vendored_dir(r), None, "{} is an optional script face", r.1);
    }
    assert!(FACES.iter().all(|r| !r.0.to_ascii_lowercase().contains("dejavu")), "DejaVu is not vendored");
    for (i, r) in FACES.iter().enumerate() {
        assert!(FACES.iter().skip(i + 1).all(|s| s.1 != r.1), "{} twice", r.1);
        assert_eq!(face_row(r.1).map(|x| x.0), Some(r.0));
    }
}

/// Every keyword round-trips (case-insensitive) and asks for its role.
#[test]
fn generic_keywords_and_roles() {
    for g in GENERICS {
        assert_eq!(Generic::parse(g.keyword()), Some(g));
        assert_eq!(Generic::parse(&g.keyword().to_ascii_uppercase()), Some(g));
    }
    assert_eq!(Generic::parse("Serif"), Some(Generic::Serif));
    assert_eq!(Generic::parse("times"), None);
    let role = |k: &str| Generic::parse(k).unwrap().role();
    for k in ["serif", "ui-serif", "math", "fangsong"] {
        assert_eq!(role(k), Role::Serif, "{k}");
    }
    for k in ["monospace", "ui-monospace"] {
        assert_eq!(role(k), Role::Mono, "{k}");
    }
    for k in ["sans-serif", "system-ui", "ui-sans-serif", "ui-rounded", "cursive", "fantasy", "emoji"] {
        assert_eq!(role(k), Role::Sans, "{k}");
    }
}

/// The one function over whole family lists: generics, named families, the walk, CSS-wide words, the standard font.
#[test]
fn family_lists() {
    let r = role_of_family_list;
    assert_eq!(r("serif"), Some(Role::Serif));
    assert_eq!(r("sans-serif"), Some(Role::Sans));
    assert_eq!(r("monospace"), Some(Role::Mono));
    assert_eq!(r("system-ui"), Some(Role::Sans));
    assert_eq!(r("ui-sans-serif"), Some(Role::Sans));
    assert_eq!(r("ui-serif"), Some(Role::Serif));
    assert_eq!(r("ui-monospace"), Some(Role::Mono));
    assert_eq!(r("cursive"), Some(Role::Sans));
    assert_eq!(r("fantasy"), Some(Role::Sans));
    assert_eq!(r("\"Courier New\", monospace"), Some(Role::Mono));
    assert_eq!(r("'Times New Roman', Times, serif"), Some(Role::Serif));
    assert_eq!(r("Arial, sans-serif"), Some(Role::Sans));
    assert_eq!(r("Helvetica"), Some(Role::Sans));
    assert_eq!(r("Georgia"), Some(Role::Serif));
    assert_eq!(r("Menlo, Consolas, monospace"), Some(Role::Mono));
    assert_eq!(r("-apple-system, BlinkMacSystemFont, \"Segoe UI\", Roboto, sans-serif"), Some(Role::Sans));
    // the walk: an undecided name falls through to the next entry (the old classifier read the first entry only)
    assert_eq!(r("Frobnitz, monospace"), Some(Role::Mono));
    assert_eq!(r("\"Unknown Face\", serif"), Some(Role::Serif));
    // a quoted generic is a NAME (css-fonts-4 §4.2): 'serif' quoted is decided by its words, which say serif
    assert_eq!(r("'monospace', serif"), Some(Role::Mono));
    // nothing decides: the UA default, Chromium's standard font (Times New Roman)
    assert_eq!(r("Frobnitz"), Some(STANDARD_ROLE));
    assert_eq!(STANDARD_ROLE, Role::Serif);
    // the cascade keeps inheriting
    for w in ["", "  ", "inherit", "initial", "unset", "revert", "revert-layer", "INHERIT"] {
        assert_eq!(r(w), None, "{w:?}");
    }
    assert_eq!(named_family_role("Source Serif Pro"), Some(Role::Serif));
    assert_eq!(named_family_role("Open Sans"), Some(Role::Sans));
    assert_eq!(named_family_role("PT Sans Serif"), Some(Role::Sans));
    assert_eq!(named_family_role("Fira Code"), Some(Role::Mono));
    assert_eq!(named_family_role("Frobnitz"), None);
}

/// The one stand-in rule: a role with a loaded face draws itself; Serif (no serif face) and a missing Mono draw Sans.
#[test]
fn draw_role_stand_in() {
    let inter: &'static [u8] = Box::leak(std::fs::read(repo().join("fonts/inter/InterVariable.ttf")).unwrap().into_boxed_slice());
    let jb: &'static [u8] = Box::leak(std::fs::read(repo().join("fonts/jetbrains-mono/JetBrainsMono-Variable.ttf")).unwrap().into_boxed_slice());
    let mut e = Engine::new(1 << 20);
    e.add_face("inter", Role::Sans, false, Font::parse(inter).unwrap());
    assert_eq!(e.draw_role(Role::Mono), Role::Sans, "no mono loaded");
    e.add_face("jetbrains-mono", Role::Mono, false, Font::parse(jb).unwrap());
    assert_eq!(e.draw_role(Role::Mono), Role::Mono);
    assert_eq!(e.draw_role(Role::Sans), Role::Sans);
    assert_eq!(e.draw_role(Role::Serif), Role::Sans, "serif draws the stand-in");
}

/// The ring-3 loader over an in-memory volume: the table's rows for the asked roles, the first required, the CJK
/// collection skipped, the directory pinned to the one holding the first row.
#[test]
fn ring3_loader() {
    use font_core::ui::{load_faces, LoadErr};
    let file = |rel: &str| std::fs::read(repo().join(rel)).unwrap();
    let mut asked: Vec<String> = Vec::new();
    let mut read = |p: &[u8]| -> Result<Vec<u8>, i64> {
        let p = core::str::from_utf8(p).unwrap().to_string();
        asked.push(p.clone());
        match p.as_str() {
            "/boot/system/fonts/InterVariable.ttf" => Ok(file("fonts/inter/InterVariable.ttf")),
            "/boot/system/fonts/JetBrainsMono-Variable.ttf" => Ok(file("fonts/jetbrains-mono/JetBrainsMono-Variable.ttf")),
            _ => Err(-2),
        }
    };
    let mut e = Engine::new(1 << 20);
    let l = load_faces(&mut e, &[Role::Sans, Role::Mono, Role::Serif, Role::Fallback, Role::Script], &mut read).ok().unwrap();
    assert_eq!(l.names, ["inter", "jetbrains-mono"]);
    assert_eq!(l.faces, 2);
    assert!(l.sans.is_some() && l.mono.is_some());
    assert!(asked.iter().all(|p| !p.ends_with(".ttc")), "the collection is never read by ring 3");
    assert!(asked.iter().skip(2).all(|p| p.starts_with("/boot/")), "pinned to the first row's directory: {asked:?}");
    // Sans required: a volume without it is the reader's error
    let mut none = |_: &[u8]| -> Result<Vec<u8>, i64> { Err(-2) };
    let mut e2 = Engine::new(1 << 20);
    assert!(matches!(load_faces(&mut e2, &[Role::Sans, Role::Mono], &mut none), Err(LoadErr::Read(-2))));
    assert_eq!(l.dir, Some("/boot/system/fonts"));
}

/// A face read SHORT is refused (whole: accepted; the first half: refused, the loader's `Parse`), never drawn as nothing.
#[test]
fn short_read_refused() {
    use font_core::ui::{load_faces, LoadErr};
    let inter = std::fs::read(repo().join("fonts/inter/InterVariable.ttf")).unwrap();
    assert!(sfnt_whole(&inter));
    let half = inter[..inter.len() / 2].to_vec();
    assert!(Font::parse(&half).is_ok(), "the directory parses: why the check exists");
    assert!(!sfnt_whole(&half));
    let mut read = |p: &[u8]| -> Result<Vec<u8>, i64> { if p.ends_with(b"InterVariable.ttf") { Ok(half.clone()) } else { Err(-2) } };
    let mut e = Engine::new(1 << 20);
    assert!(matches!(load_faces(&mut e, &[Role::Sans, Role::Mono], &mut read), Err(LoadErr::Parse)));
}

/// The one face reader: short chunks are not the end, a failed chunk after the first is retried twice, a persistent
/// failure and an absent file are errors (never a truncated face), and the cap is a refusal.
#[test]
fn read_whole_short_chunks() {
    use font_core::ui::read_whole;
    let file: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
    // a reader that answers at most 1000 bytes a call however much was asked
    let mut short = |_: &[u8], off: u64, b: &mut [u8]| -> i64 {
        let off = off as usize;
        let n = b.len().min(1000).min(file.len().saturating_sub(off));
        b[..n].copy_from_slice(&file[off..off + n]);
        n as i64
    };
    assert_eq!(read_whole(b"/f", 1 << 20, 32 * 1024, &mut short).unwrap(), file);
    // one failure mid-file, then fine: retried, whole
    let mut failed = false;
    let mut flaky = |_: &[u8], off: u64, b: &mut [u8]| -> i64 {
        if off >= 40_000 && !failed {
            failed = true;
            return -11;
        }
        let off = off as usize;
        let n = b.len().min(file.len().saturating_sub(off));
        b[..n].copy_from_slice(&file[off..off + n]);
        n as i64
    };
    assert_eq!(read_whole(b"/f", 1 << 20, 32 * 1024, &mut flaky).unwrap(), file);
    // failing for good mid-file: the error, not a truncated file
    let mut broken = |_: &[u8], off: u64, b: &mut [u8]| -> i64 {
        if off > 0 { return -5 }
        let n = b.len().min(file.len());
        b[..n].copy_from_slice(&file[..n]);
        n as i64
    };
    assert_eq!(read_whole(b"/f", 1 << 20, 32 * 1024, &mut broken), Err(-5));
    let mut absent = |_: &[u8], _: u64, _: &mut [u8]| -> i64 { -2 };
    assert_eq!(read_whole(b"/f", 1 << 20, 32 * 1024, &mut absent), Err(-2));
    assert_eq!(read_whole(b"/f", 50_000, 32 * 1024, &mut short), Err(-34), "the cap refuses");
}

/// The one table agrees with the host lib tests' vendored font set (AETHERFONTHERMETIC SR1303's `TEST_GENERICS`,
/// handlers/aether/src/fonts/mod.rs on exec-rmbp-aetherfonthermetic): each generic's role, drawn through the stand-in
/// rule over the vendored faces, is the face whose name-table family that const names first — serif, sans-serif,
/// cursive, fantasy, system-ui and the standard font Inter Variable, monospace JetBrains Mono. Written out here so a
/// change on either side reds one of the two.
#[test]
fn agrees_with_the_host_test_generics() {
    let want: [(&str, &str); 6] = [
        ("serif", "Inter Variable"),
        ("sans-serif", "Inter Variable"),
        ("monospace", "JetBrains Mono"),
        ("cursive", "Inter Variable"),
        ("fantasy", "Inter Variable"),
        ("system-ui", "Inter Variable"),
    ];
    let mut e = Engine::new(1 << 20);
    for row in FACES.iter().filter(|r| vendored_dir(r).is_some()) {
        let b: &'static [u8] = Box::leak(std::fs::read(repo().join("fonts").join(vendored_dir(row).unwrap()).join(row.0)).unwrap().into_boxed_slice());
        e.add_face(row.1, row.2, row.3, Font::parse(b).unwrap());
    }
    let family_of = |role: Role| -> String {
        let drew = e.draw_role(role);
        let row = primary_row(drew).unwrap();
        let b = std::fs::read(repo().join("fonts").join(vendored_dir(row).unwrap()).join(row.0)).unwrap();
        font_core::name::family(&Font::parse(&b).unwrap()).unwrap()
    };
    for (k, fam) in want {
        assert_eq!(family_of(Generic::parse(k).unwrap().role()), fam, "{k}");
    }
    assert_eq!(family_of(STANDARD_ROLE), "Inter Variable", "the standard font");
    assert_eq!(family_of(role_of_family_list("No Such Face").unwrap()), "Inter Variable", "an unknown family is the standard font");
}

/// AETHERFACES2 D3 (SR10255): the ONE chain. `load_chain` = primaries + CHAIN, eager; `extend_chain` adds the CHAIN rows
/// later at their TABLE position (the slots end in FACES order whatever order the rows arrive in); `covers` tells when
/// a string needs the chain.
#[test]
fn one_chain_eager_and_lazy() {
    use font_core::ui::{covers, extend_chain, load_chain, load_faces, table_position, CHAIN, FACES};
    assert_eq!(CHAIN, [Role::Fallback, Role::Script]);
    let file = |rel: &str| std::fs::read(repo().join(rel)).unwrap();
    let vol = |p: &[u8]| -> Result<Vec<u8>, i64> {
        match core::str::from_utf8(p).unwrap() {
            "/system/fonts/InterVariable.ttf" => Ok(file("fonts/inter/InterVariable.ttf")),
            "/system/fonts/JetBrainsMono-Variable.ttf" => Ok(file("fonts/jetbrains-mono/JetBrainsMono-Variable.ttf")),
            "/system/fonts/NotoSans-Variable.ttf" => Ok(file("fonts/noto-sans/NotoSans-Variable.ttf")),
            _ => Err(-2),
        }
    };
    // eager (AETHER.ELF): Sans, Mono, Serif (no row), then the chain
    let mut e = Engine::new(1 << 20);
    let l = load_chain(&mut e, &[Role::Sans, Role::Mono, Role::Serif], &mut { vol }).ok().unwrap();
    assert_eq!(l.names, ["inter", "jetbrains-mono", "noto-sans"]);
    // lazy (MIDDEN.ELF / UNA.ELF): Mono at start; Greek is in JetBrains Mono, Georgian is not -> the chain
    let mut m = Engine::new(1 << 20);
    let l = load_faces(&mut m, &[Role::Mono], &mut { vol }).ok().unwrap();
    assert_eq!(l.names, ["jetbrains-mono"]);
    assert!(covers(&m, "plain ASCII \t\u{200d}"));
    // a character Noto Sans has and JetBrains Mono lacks
    let noto = font_core::Font::parse(Box::leak(file("fonts/noto-sans/NotoSans-Variable.ttf").into_boxed_slice())).unwrap();
    let c = (0xA0u32..0x3000).filter_map(char::from_u32).find(|&c| noto.glyph_index(c) != 0 && !covers(&m, &c.to_string())).expect("Noto Sans adds a character");
    let s = format!("ok {c}");
    assert!(!covers(&m, &s), "{c:?} is not in JetBrains Mono");
    let x = extend_chain(&mut m, l.dir, &mut { vol });
    assert_eq!(x.names, ["noto-sans"]);
    assert!(covers(&m, &s), "Noto Sans holds {c:?}");
    assert!(extend_chain(&mut m, l.dir, &mut { vol }).faces == 0, "a row already loaded is not read again");
    // the table position: a chain row arriving after a later primary still lands before it in table order
    let mut t = Engine::new(1 << 20);
    let order = |e: &Engine| e.slots().iter().map(|s| FACES.iter().position(|r| r.1 == s.name).unwrap()).collect::<Vec<_>>();
    let _ = load_faces(&mut t, &[Role::Fallback], &mut { vol }).ok().unwrap();
    let inter = FACES.iter().find(|r| r.1 == "inter").unwrap();
    assert_eq!(table_position(&t, inter), 0, "inter's row is before noto-sans'");
    // a Script row loaded at start (any valid face stands in for the Hebrew file on this fake volume), the Fallback row
    // later: Noto Sans must land BEFORE the script face, at its table position, not at the end
    let vol2 = |p: &[u8]| -> Result<Vec<u8>, i64> {
        if p == b"/system/fonts/NotoSansHebrew-Regular.ttf" { Ok(file("fonts/jetbrains-mono/JetBrainsMono-Variable.ttf")) } else { vol(p) }
    };
    let mut t2 = Engine::new(1 << 20);
    let l2 = load_faces(&mut t2, &[Role::Sans, Role::Script], &mut { vol2 }).ok().unwrap();
    assert_eq!(l2.names, ["inter", "noto-hebrew"]);
    let x2 = extend_chain(&mut t2, l2.dir, &mut { vol2 });
    assert_eq!(x2.names, ["noto-sans"]);
    let o = order(&t2);
    assert_eq!(t2.slots().iter().map(|s| s.name).collect::<Vec<_>>(), ["inter", "noto-sans", "noto-hebrew"]);
    assert!(o.windows(2).all(|w| w[0] < w[1]), "slots in table order: {o:?}");
}

/// AETHERFACES2 D2 (SR10255): Settings offers only the UI families the table can fill (no Serif row: no "serif").
#[test]
fn ui_families_offered_are_the_filled_roles() {
    use font_core::ui::{ui_families_offered, ui_family_role, UI_FAMILIES};
    assert_eq!(UI_FAMILIES.map(|(w, _)| w), ["sans", "serif", "mono"], "prefs_core's display.font enum words");
    assert_eq!(ui_families_offered().collect::<Vec<_>>(), ["sans", "mono"]);
    assert_eq!(ui_family_role("serif"), Role::Sans, "a stored serif draws the stand-in");
    assert_eq!(ui_family_role("mono"), Role::Mono);
    assert_eq!(ui_family_role("bogus"), Role::Sans);
}
