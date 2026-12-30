// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The tests of `db.rs`: its matching, its fallback order and its families, against fontconfig where the host has it.

use super::*;

fn st(weight: f32, slant: Slant, stretch: f32) -> Style {
    Style { weight, slant, stretch }
}

/// css-fonts-4 §5.2 known answers.
#[test]
fn match_style_kat() {
    let n = Slant::Normal;
    let fam =
        [st(300.0, n, 100.0), st(400.0, n, 100.0), st(500.0, n, 100.0), st(700.0, n, 100.0), st(900.0, n, 100.0)];
    let pick = |w: f32| fam[match_style(&fam, st(w, n, 100.0)).unwrap()].weight;
    assert_eq!(pick(400.0), 400.0);
    assert_eq!(pick(450.0), 500.0, "400..500: heavier up to 500 first");
    assert_eq!(pick(600.0), 700.0, "> 500: heavier first");
    assert_eq!(pick(950.0), 900.0, "then lighter");
    assert_eq!(pick(350.0), 300.0, "< 400: lighter first");
    assert_eq!(pick(200.0), 300.0, "then heavier");
    let two = [st(300.0, n, 100.0), st(700.0, n, 100.0)];
    assert_eq!(two[match_style(&two, st(450.0, n, 100.0)).unwrap()].weight, 300.0, "450: lighter before > 500");
    // style: italic falls back to oblique before normal; normal prefers oblique over italic
    let sl = [st(400.0, Slant::Normal, 100.0), st(400.0, Slant::Oblique, 100.0), st(400.0, Slant::Italic, 100.0)];
    assert_eq!(sl[match_style(&sl[..2], st(400.0, Slant::Italic, 100.0)).unwrap()].slant, Slant::Oblique);
    let oi = [sl[1], sl[2]];
    assert_eq!(oi[match_style(&oi, st(400.0, Slant::Normal, 100.0)).unwrap()].slant, Slant::Oblique);
    // stretch is decided before style and weight: ≤ 100% narrower first, > 100% wider first
    let sw = [st(400.0, n, 75.0), st(700.0, n, 100.0), st(400.0, n, 125.0)];
    assert_eq!(sw[match_style(&sw, st(400.0, n, 87.5)).unwrap()].stretch, 75.0);
    assert_eq!(sw[match_style(&sw, st(400.0, n, 112.5)).unwrap()].stretch, 125.0);
    assert_eq!(sw[match_style(&sw, st(400.0, n, 100.0)).unwrap()].weight, 700.0, "the only 100% face");
    // Blink's synthesis
    assert_eq!(synthesis(st(400.0, n, 100.0), st(700.0, Slant::Italic, 100.0)), (true, true));
    assert_eq!(synthesis(st(500.0, n, 100.0), st(700.0, n, 100.0)), (false, false), "700 is not > 500 + 200");
    assert_eq!(synthesis(st(400.0, Slant::Italic, 100.0), st(400.0, Slant::Oblique, 100.0)), (false, false));
}

#[test]
fn style_of_dejavu() {
    let Ok(d) = std::fs::read("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf") else { return crate::test_fetch::skipped("DejaVuSans-Bold.ttf is not installed here") };
    let f = Font::parse(&d).unwrap();
    assert_eq!(style_of(&f), st(700.0, Slant::Normal, 100.0));
    let Ok(d) = std::fs::read("/usr/share/fonts/truetype/liberation/LiberationSerif-Italic.ttf") else { return crate::test_fetch::skipped("LiberationSerif-Italic.ttf is not installed here") };
    assert_eq!(style_of(&Font::parse(&d).unwrap()).slant, Slant::Italic);
}

/// Family resolution as Chromium does it on this host, and the fallback order against `fc-match -s`.
#[test]
fn resolution_and_fallback_vs_fontconfig() {
    let db = db();
    if !crate::test_fetch::has_font("") {
        return;
    }
    let has = |f: &str| {
        let here = crate::test_fetch::has_font(f);
        assert!(!here || db.installed(f).is_some(), "{f} is installed and not in the database");
        here
    };
    if has("Liberation Sans") {
        assert_eq!(db.resolve_family("Arial").as_deref(), Some("Liberation Sans"), "metric-compatible");
        assert_eq!(db.resolve_family("arial").as_deref(), Some("Liberation Sans"));
    }
    if has("Liberation Serif") {
        assert_eq!(db.resolve_family("Times New Roman").as_deref(), Some("Liberation Serif"));
    }
    if has("DejaVu Sans Mono") {
        assert_eq!(db.resolve_family("Monospace").as_deref(), Some("DejaVu Sans Mono"), "fontconfig's monospace");
    }
    assert_eq!(db.resolve_family("Helvetica Neue"), None, "a non-equivalent substitute is refused");
    assert_eq!(db.resolve_family("NoSuchFamily"), None);
    // fc-match -s sans-serif is the oracle for the fallback order (skipped without fontconfig's tools), for the families that the
    // host's configuration names. Behind them come those it does not name, in an order of fontconfig's own that is not ours
    // (HOST-REDS-10, SR2092): `own_faces_fallback_vs_fontconfig` judges that place with one face in it.
    let Some((of, wd)) = fallback_vs_fc(db, db.fallback_order(), None) else { return crate::test_fetch::skipped("fontconfig's fc-match is not here") };
    assert_eq!(of, wd, "family order (typographic family) of the first fc-match -s sans-serif faces");
    if wd.is_empty() {
        crate::test_fetch::skipped("no family that the configuration names for sans-serif is here");
    }
}

/// TEXT-HOST-SANS (LEDGER SR2091): `sans`, which is what `system-ui` is on Linux, is the configuration's sans-serif. By the rule of
/// the stock fonts.conf, and by that of 49-sansserif.conf where the first is not there; a name no rule knows is still nobody's.
#[test]
fn sans_is_the_sans_serif_of_the_configuration() {
    let to = r#"<match target="pattern"><test qual="any" name="family"><string>sans</string></test><edit name="family" mode="assign" binding="same"><string>sans-serif</string></edit></match>"#;
    let last = r#"<match target="pattern"><test qual="all" name="family" compare="not_eq"><string>sans-serif</string></test><edit name="family" mode="append_last"><string>sans-serif</string></edit></match>"#;
    let alias = "<alias><family>sans-serif</family><prefer><family>Desk Sans</family><family>Noto Sans CJK SC</family></prefer></alias>";
    for rules in [to.to_string() + last, to.to_string(), last.to_string()] {
        let mut c = Config::default();
        c.read_str(&format!("<fontconfig>{rules}{alias}</fontconfig>"), Path::new("/etc/fonts"));
        let d = fake_db(&["Other", "Noto Sans CJK SC", "Desk Sans"], c);
        for name in ["sans", "Sans", d.generic_in(false, "system-ui")] {
            assert_eq!(d.resolve_family(name).as_deref(), Some("Desk Sans"), "{name}: {rules}");
        }
        for name in ["NoSuchFamily", "Helvetica Neue", "sans-seriff"] {
            assert_eq!(d.resolve_family(name), None, "{name}: {rules}");
        }
        // SimHei may have Noto Sans CJK SC in its place (Skia's table), but only from a rule about SimHei: fontconfig's own answer here
        // is Desk Sans, which Skia refuses.
        assert_eq!(d.resolve_family("SimHei"), None, "{rules}");
    }
    assert_eq!(fake_db(&["Desk Sans"], Config::default()).resolve_family("sans"), None, "no configuration names one");
}

/// TEXT-HOST-SANS (SR2091): the same questions to fc-match, with the same configuration and the faces of the tree.
#[test]
fn own_faces_families_vs_fontconfig() {
    let (db, file) = own_config("families");
    for (name, want) in [("sans", "Noto Sans"), ("serif", "Inter Variable"), ("monospace", "JetBrains Mono"), (db.generic_in(false, "system-ui"), "Noto Sans"), ("Nobody", "Noto Sans")] {
        let first = db.config.expand(&[name]).iter().find_map(|f| db.installed(f));
        assert_eq!(first.as_deref(), Some(want), "{name}");
        assert_eq!(db.resolve_family(name).as_deref(), (name != "Nobody").then_some(want), "{name}: a stranger is taken for a generic name alone");
        match std::process::Command::new("fc-match").args(["--format", "%{family}", name]).env("FONTCONFIG_FILE", &file).output() {
            Ok(o) => assert_eq!(String::from_utf8_lossy(&o.stdout), want, "fc-match {name}"),
            Err(_) => crate::test_fetch::skipped("fontconfig's fc-match is not here"),
        }
    }
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

/// A configuration of this test's own: the three faces of the tree (fonts/), what the stock files say of `sans` and of a name they do
/// not know (fonts.conf, 49-sansserif.conf), and one family or two for each generic. The host's fonts and files are not in it.
fn own_config(test: &str) -> (FontDb, PathBuf) {
    let dir = std::env::temp_dir().join(format!("text-host-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let not = |g: &str| format!(r#"<test qual="all" name="family" compare="not_eq"><string>{g}</string></test>"#);
    let alias = |g: &str, to: &[&str]| format!("<alias><family>{g}</family><prefer>{}</prefer></alias>", to.iter().map(|f| format!("<family>{f}</family>")).collect::<String>());
    let text = format!(
        r#"<?xml version="1.0"?><!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd"><fontconfig><dir>{}</dir><cachedir>{}</cachedir>
        <match target="pattern"><test qual="any" name="family"><string>sans</string></test><edit name="family" mode="assign" binding="same"><string>sans-serif</string></edit></match>
        <match target="pattern">{}{}{}<edit name="family" mode="append_last"><string>sans-serif</string></edit></match>{}{}{}</fontconfig>"#,
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts").canonicalize().unwrap().display(),
        dir.join("cache").display(),
        not("sans-serif"),
        not("serif"),
        not("monospace"),
        alias("sans-serif", &["Noto Sans", "Inter Variable"]),
        alias("serif", &["Inter Variable"]),
        alias("monospace", &["JetBrains Mono"]),
    );
    let file = dir.join("fonts.conf");
    std::fs::write(&file, text).unwrap();
    let mut c = Config::default();
    c.read_file(&file, 0);
    (FontDb::discover(c), file)
}

/// HOST-REDS-10 (SR2092): the fallback order over faces and a configuration that are the same on every machine: the two families it
/// names in its order, then the one it does not. Written out here, and asked of fc-match where there is one.
#[test]
fn own_faces_fallback_vs_fontconfig() {
    let (db, file) = own_config("fallback");
    let want = ["Noto Sans", "Inter Variable", "JetBrains Mono"];
    let ours: Vec<&str> = db.fallback_order().iter().map(|&i| db.faces[i].families[0].as_str()).collect();
    assert_eq!(ours, want);
    match fallback_vs_fc(&db, db.fallback_order(), Some(&file)) {
        Some((of, wd)) => assert_eq!((of, wd.len()), (wd, 3), "fc-match, asked with the same configuration"),
        None => crate::test_fetch::skipped("fontconfig's fc-match is not here"),
    }
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

// AETHERFONTDBORACLE (SR430): the fc-match oracle keyed on the family both sides agree on. fontconfig lists a
// face's typographic family (name ID 16) first and the legacy family (ID 1) second, so a static cut
// ("Inter Medium", ID 16 "Inter") is grouped under its typographic family; FaceInfo.families[0] is ID 1.
/// fontconfig's family[0] for a face: name ID 16 (English first) when present, else name ID 1; the face's
/// `families[0]` when it does not load.
fn typographic_family(f: &FaceInfo) -> String {
    crate::load_face(f)
        .and_then(|face| {
            font_core::name::values(&face.font, font_core::name::TYPOGRAPHIC_FAMILY)
                .into_iter()
                .next()
                .or_else(|| font_core::name::family(&face.font))
        })
        .or_else(|| f.families.first().cloned())
        .unwrap_or_default()
}

/// The fallback family order `ours` against `fc-match -s sans-serif`: (ours' first families, fc-match's first
/// families), both keyed by [`typographic_family`] and consecutive-deduped, over the first six fc-match faces
/// this database indexes. `own`: the configuration both read; None: the host's, and then of both orders only the families that it
/// names. None without fontconfig's tools.
fn fallback_vs_fc(db: &FontDb, ours: &[usize], own: Option<&Path>) -> Option<(Vec<String>, Vec<String>)> {
    let named = db.config.expand(&["sans-serif"]);
    let counts = |i: &usize| own.is_some() || db.faces[*i].families.iter().any(|f| named.iter().any(|n| family_eq(n, f)));
    let out = std::process::Command::new("fc-match")
        .args(["-s", "--format", "%{file}#%{index}\\n", "sans-serif"])
        .envs(own.map(|f| ("FONTCONFIG_FILE", f)))
        .output()
        .ok()?;
    let key = |f: &FaceInfo| format!("{}#{}", f.path.display(), f.index);
    let want: Vec<usize> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| db.faces.iter().position(|f| key(f) == l))
        .filter(counts)
        .collect();
    let mut wd: Vec<String> = Vec::new();
    for &i in want.iter().take(6) {
        let f = typographic_family(&db.faces[i]);
        if wd.last() != Some(&f) {
            wd.push(f);
        }
    }
    let mut of: Vec<String> = Vec::new();
    for &i in ours.iter().filter(|i| counts(i)) {
        if of.len() == wd.len() {
            break;
        }
        let f = typographic_family(&db.faces[i]);
        if of.last() != Some(&f) {
            of.push(f);
        }
    }
    Some((of, wd))
}

/// The oracle still fails on a wrong order: the real fallback order with the second family's first face moved
/// to the front is rejected by the same comparison (skipped without faces, fontconfig's tools or two families).
#[test]
fn fontdb_oracle_rejects_swapped_order() {
    let (own, file) = own_config("swapped");
    for (db, conf) in [(&own, Some(file.as_path())), (db(), None)] {
        let order = db.fallback_order();
        let Some((_, wd)) = fallback_vs_fc(db, order, conf) else { return crate::test_fetch::skipped("fontconfig's fc-match is not here") };
        if wd.len() < 2 {
            crate::test_fetch::skipped("fewer than two of the families that the configuration names are here");
            break;
        }
        let k = order.iter().position(|&i| typographic_family(&db.faces[i]) == wd[1]).unwrap();
        let mut swapped = vec![order[k]];
        swapped.extend(order.iter().copied().filter(|&i| i != order[k]));
        let (of, wd) = fallback_vs_fc(db, &swapped, conf).unwrap();
        assert_ne!(of, wd, "a swapped fallback order must fail the fc-match oracle");
    }
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

// AETHER-FONTDB-LAZY (SR419): header-only discovery.
fn same_records(a: &[FaceInfo], b: &[FaceInfo]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.path == y.path
                && x.index == y.index
                && x.families == y.families
                && x.full_names == y.full_names
                && x.style == y.style
        })
}

/// One small real face: indexed from far fewer bytes than the file, the same record as the whole-file read,
/// and it still shapes a glyph once `load_face` reads it.
#[test]
fn fontdb_lazy_fixture_kat() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts/jetbrains-mono");
    let file = dir.join("JetBrainsMono-Variable.ttf");
    let size = std::fs::metadata(&file).expect("fixture font").len();
    let db = FontDb::discover(Config { dirs: vec![dir], ..Default::default() });
    assert_eq!(db.faces.len(), 1, "{:?}", db.faces);
    assert!(db.faces[0].families.iter().any(|f| f == "JetBrains Mono"), "{:?}", db.faces[0].families);
    let n = db.discover_bytes();
    assert!(n > 0 && n < size, "bytes_read {n} vs file {size}");
    let whole = faces_in_bytes(&std::fs::read(&file).unwrap(), &file);
    assert!(same_records(&db.faces, &whole), "{:?} vs {:?}", db.faces, whole);
    let face = crate::load_face(&db.faces[0]).expect("the lazy load");
    let g = face.glyph_for_char('A').expect("a glyph for A");
    assert!(face.font.glyph_path(g).is_some_and(|p| !p.is_empty()), "A has an outline");
}

/// Every face file of the host (skipped without /usr/share/fonts): the header index equals the whole-file one.
#[test]
fn fontdb_lazy_matches_whole_read() {
    let mut files = Vec::new();
    walk_dir(Path::new("/usr/share/fonts"), &mut files, 0);
    let (mut header_bytes, mut whole_bytes) = (0u64, 0u64);
    if files.is_empty() {
        crate::test_fetch::skipped("no font is installed here");
    }
    for p in &files {
        let Ok(data) = std::fs::read(p) else { continue };
        let (head, n) = faces_in_header(p);
        let whole = faces_in_bytes(&data, p);
        assert!(same_records(&head, &whole), "{}: {:?} vs {:?}", p.display(), head, whole);
        header_bytes += n;
        whole_bytes += data.len() as u64;
    }
    assert!(header_bytes * 10 <= whole_bytes, "header reads {header_bytes} of {whole_bytes}");
}

// AETHER-MACGENERICS (SR418): fake databases (no font files are read: resolution looks at family names only).
fn fake_db(families: &[&str], config: Config) -> FontDb {
    let faces = families
        .iter()
        .map(|f| FaceInfo {
            path: PathBuf::from(format!("/fake/{f}.ttf")),
            index: 0,
            families: vec![f.to_string()],
            full_names: Vec::new(),
            style: Style::default(),
        })
        .collect();
    FontDb::from_faces(faces, config)
}

/// The macOS table on a stock Mac (no fonts.conf, so no aliases): Chromium-mac's picks, the next candidate
/// when one is absent, and a miss stays a miss.
#[test]
fn macgenerics_macos_table_kat() {
    let d = fake_db(&["Helvetica", "Times", "Menlo"], Config::default());
    assert_eq!(d.generic_in(true, "sans-serif"), "Helvetica");
    assert_eq!(d.generic_in(true, "serif"), "Times");
    assert_eq!(d.generic_in(true, "monospace"), "Menlo", "no Courier: Menlo");
    assert_eq!(d.generic_in(true, "system-ui"), "Helvetica", "no SF face, no Helvetica Neue");
    assert_eq!(d.generic_in(true, "ui-monospace"), "Menlo");
    assert_eq!(d.generic_in(true, "cursive"), "Apple Chancery", "none installed: the first candidate");
    assert_eq!(d.resolve_family(d.generic_in(true, "cursive")), None, "a miss stays a miss");
    assert_eq!(d.generic_in(true, "math"), "math", "no row: the keyword itself");
    let d = fake_db(&["Helvetica", "Times", "Menlo", "Courier", "System Font"], Config::default());
    assert_eq!(d.generic_in(true, "monospace"), "Courier");
    assert_eq!(d.generic_in(true, "system-ui"), "System Font");
    assert_eq!(d.resolve_family(d.generic_in(true, "SANS-SERIF")).as_deref(), Some("Helvetica"));
}

/// The Linux table is today's six names exactly, so every Linux pick resolves as before.
#[test]
fn macgenerics_linux_unchanged_kat() {
    let today: &[(&'static str, &'static str)] = &[
        ("serif", "Times New Roman"),
        ("sans-serif", "Arial"),
        ("monospace", "Monospace"),
        ("cursive", "Comic Sans MS"),
        ("fantasy", "Impact"),
        ("system-ui", "sans"),
    ];
    let t = generics_for(false);
    assert_eq!(t.len(), today.len());
    for ((k, cands), (tk, tn)) in t.iter().zip(today) {
        assert_eq!((*k, *cands), (*tk, &[*tn][..]));
    }
    let mut c = Config::default();
    c.read_str(
        r#"<fontconfig>
  <alias><family>sans-serif</family><prefer><family>DejaVu Sans</family></prefer></alias>
  <alias><family>sans</family><prefer><family>DejaVu Sans</family></prefer></alias>
  <alias><family>serif</family><prefer><family>DejaVu Serif</family></prefer></alias>
  <alias><family>monospace</family><prefer><family>DejaVu Sans Mono</family></prefer></alias>
</fontconfig>"#,
        Path::new("/etc/fonts"),
    );
    let d = fake_db(&["DejaVu Sans", "DejaVu Serif", "DejaVu Sans Mono"], c);
    for (k, n) in today {
        assert_eq!(d.generic_in(false, *k), *n, "{k}: today's name");
    }
    assert_eq!(d.resolve_family(d.generic_in(false, "monospace")).as_deref(), Some("DejaVu Sans Mono"));
    assert_eq!(d.resolve_family(d.generic_in(false, "system-ui")).as_deref(), Some("DejaVu Sans"));
    assert_eq!(d.resolve_family(d.generic_in(false, "sans-serif")), None, "Arial: no metric-compatible face");
    assert_eq!(d.generic_in(false, "ui-monospace"), "ui-monospace", "no Linux row");
}

/// AETHERFONTDBFALLBACK (SR425) oracle: the fallback order with the Latin rank read from each WHOLE file
/// (the pre-SR425 shape), parsed with font_core and dropped (no leak).
fn whole_order(db: &FontDb) -> Vec<usize> {
    let expanded = db.config.expand(&["sans-serif"]);
    let mut last: Option<(PathBuf, Option<Vec<u8>>)> = None;
    let mut idx: Vec<(usize, usize, (f32, f32, f32), usize)> = Vec::new();
    for (i, f) in db.faces.iter().enumerate() {
        let r = f
            .families
            .iter()
            .filter_map(|n| expanded.iter().position(|e| family_eq(e, n)))
            .min()
            .unwrap_or(usize::MAX);
        let st = fc_default_key(f.style); // AETHERFALLBACKFCPATTERNORDER (SR787): the walk's own key
        let lr = if r == usize::MAX {
            if last.as_ref().is_none_or(|(p, _)| *p != f.path) {
                last = Some((f.path.clone(), std::fs::read(&f.path).ok()));
            }
            let data = last.as_ref().and_then(|(_, d)| d.as_deref());
            match data.and_then(|d| Font::parse_face(d, f.index).ok()) {
                None => 2,
                Some(face) if ('a'..='z').all(|c| face.glyph_index(c) != 0) => 0,
                Some(_) => 1,
            }
        } else {
            0
        };
        idx.push((r, lr, st, i));
    }
    idx.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    idx.into_iter().map(|t| t.3).collect()
}

/// AETHERFONTDBFALLBACK (SR425): over the repo's fixture fonts with no fonts.conf aliases (the stock-Mac
/// case: every face unranked, so every face takes the Latin rank), the bounded cmap read gives the same
/// fallback order as the whole-file read, reads fewer bytes than the files hold, and answers coverage as
/// the whole parsed face does (the Symbol U+F000 rule included).
#[test]
fn fallback_bounded_rank_kat() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dirs = vec![root.join("fonts"), root.join("unaos/libs/text/font_core/tests/data")];
    let db = FontDb::discover(Config { dirs, ..Config::default() });
    assert!(db.faces.len() >= 3, "the fixture faces (Inter, JetBrains Mono, Noto Sans) are discovered");
    let order = db.fallback_order().to_vec();
    assert_eq!(order, whole_order(&db), "the bounded rank keeps the whole-read fallback order");
    let mut paths: Vec<&PathBuf> = db.faces.iter().map(|f| &f.path).collect();
    paths.sort();
    paths.dedup();
    let total: u64 = paths.iter().filter_map(|p| std::fs::metadata(p).ok()).map(|m| m.len()).sum();
    let read = db.scan_bytes();
    assert!(read > 0 && read < total, "bytes_read {read} must be > 0 and < the files' {total}");
    let chars = ['a', 'Z', '\u{e9}', '\u{416}', '\u{4e2d}', '\u{2603}', '\u{1f600}', '\u{f041}'];
    for (i, f) in db.faces.iter().enumerate() {
        let data = std::fs::read(&f.path).unwrap();
        let face = Font::parse_face(&data, f.index).unwrap();
        for c in chars {
            let want = face.glyph_index(c) != 0;
            assert_eq!(db.covers(i, c), Some(want), "{}#{} U+{:04X}", f.path.display(), f.index, c as u32);
        }
    }
}

/// AETHERFONTDBFALLBACK (SR425): on this host's installed set the bounded rank keeps the whole-read order.
#[test]
fn fallback_order_unchanged_on_host() {
    let db = db();
    if !crate::test_fetch::has_font("") {
        return;
    }
    assert_eq!(db.fallback_order(), &whole_order(db)[..], "the host's fallback order");
}

// ---- AETHERFALLBACKFCPATTERNORDER (LEDGER SR787): the within-family fallback order is fontconfig's (named tail block) ----

/// A fake two-family database (ranked faces read no file): inside one family rank the faces sort by
/// [`fc_default_key`] (slant, then FC weight, then FC width against the default pattern), the family rank
/// first and the unaliased face last; the whole-read twin agrees.
#[test]
fn fallback_fc_default_order_kat() {
    let (n, i, o) = (Slant::Normal, Slant::Italic, Slant::Oblique);
    let face = |name: &str, family: &str, style: Style| FaceInfo {
        path: PathBuf::from(format!("/fake/{name}.ttf")),
        index: 0,
        families: vec![family.to_string()],
        full_names: vec![name.to_string()],
        style,
    };
    let faces = vec![
        face("A-Oblique", "Fam A", st(400.0, o, 100.0)),
        face("A-Bold", "Fam A", st(700.0, n, 100.0)),
        face("B-Regular", "Fam B", st(400.0, n, 100.0)),
        face("A-Italic", "Fam A", st(400.0, i, 100.0)),
        face("A-Condensed", "Fam A", st(400.0, n, 75.0)),
        face("A-Regular", "Fam A", st(400.0, n, 100.0)),
        face("Unlisted", "Unlisted", st(400.0, n, 100.0)),
    ];
    let mut c = Config::default();
    c.read_str(
        r#"<fontconfig>
  <alias><family>sans-serif</family><prefer><family>Fam A</family><family>Fam B</family></prefer></alias>
</fontconfig>"#,
        Path::new("/etc/fonts"),
    );
    let db = FontDb::from_faces(faces, c);
    let names: Vec<&str> = db.fallback_order().iter().map(|&k| db.faces[k].full_names[0].as_str()).collect();
    assert_eq!(names, ["A-Regular", "A-Condensed", "A-Bold", "A-Italic", "A-Oblique", "B-Regular", "Unlisted"]);
    assert_eq!(db.fallback_order(), &whole_order(&db)[..], "the twin reads the same key");
}

/// The host's within-family order against `fc-match -a sans-serif` (the unpruned sort): over the first 30
/// faces fc-match lists that this database indexes, grouped by consecutive first family, each group's
/// [`fc_default_key`] sequence in fc-match's order equals the one in our fallback order (blind to the order
/// of tied faces). Skipped without faces or fontconfig's tools.
#[test]
fn fallback_within_family_vs_fc_match() {
    let db = db();
    if !crate::test_fetch::has_font("") {
        return;
    }
    let Ok(out) = std::process::Command::new("fc-match")
        .args(["-a", "--format", "%{file}#%{index}\\n", "sans-serif"])
        .output()
    else {
        crate::test_fetch::skipped("fontconfig's fc-match is not here");
        return;
    };
    let key = |f: &FaceInfo| format!("{}#{}", f.path.display(), f.index);
    let mut fc: Vec<usize> = Vec::new();
    for l in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(k) = db.faces.iter().position(|f| key(f) == l) {
            if !fc.contains(&k) {
                fc.push(k);
            }
        }
        if fc.len() == 30 {
            break;
        }
    }
    let order = db.fallback_order();
    let pos = |k: usize| order.iter().position(|&x| x == k).unwrap_or(usize::MAX);
    let mut groups = 0usize;
    let mut start = 0;
    while start < fc.len() {
        let fam = &db.faces[fc[start]].families[0];
        let end = (start..fc.len()).find(|&j| &db.faces[fc[j]].families[0] != fam).unwrap_or(fc.len());
        let group = &fc[start..end];
        let theirs: Vec<(f32, f32, f32)> = group.iter().map(|&k| fc_default_key(db.faces[k].style)).collect();
        let mut ours_idx = group.to_vec();
        ours_idx.sort_by_key(|&k| pos(k));
        let ours: Vec<(f32, f32, f32)> = ours_idx.iter().map(|&k| fc_default_key(db.faces[k].style)).collect();
        assert_eq!(ours, theirs, "{fam}: our within-family order vs fc-match -a");
        groups += 1;
        start = end;
    }
    eprintln!("[fcpattern] within-family oracle faces={} groups={groups}", fc.len());
}
