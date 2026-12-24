// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The map of a scan against its document: the report it writes, the `:` line, the sheet, and a document with a held
//! statement. Moved whole out of tests/deviation.rs, which keeps the map itself.

mod deviation_common;

use scan_core::fixture::{self, Noise, Scene};
use scan_core::{DepthScale, ScanMesh, Shade, Tol, Transform, Tsdf, Vec3, colour, extract};
use vug_view::deviation::corner;
use vug_view::raster;
use vug_view::view::Preset; // VUGFACEDEVIATIONPICK (SR543): Button for the click
use vug_view::Viewer;

use deviation_common::{CENTRE, DEG, DOC, DRILL, SIZE, box_datums, journal_viewer, open, plate_top, post_side, scan};

// VUGFACEGDTREPORT (LEDGER SR571): the journal map with two callouts and a datum frame writes `<part>.vugreport` beside
// the part: the header, then the corner's own frame and callout lines (deviation::report_lines), equal to scan_core's
// formatter over scan_core's own reading of the map's basis; a map with no part path refuses ReportNoPath, nothing written.

#[test]
fn a_report_writes_the_corner_lines_beside_the_part() {
    use vug_view::deviation::{GDT_MARGIN_MM, REPORT_NO_PATH, report_lines};
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("vugfacegdtreport");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the fixture dir");
    let (part, out) = (dir.join("part.vug"), dir.join("part.vugreport"));

    // No part path: a journal never saved, a path map.
    let mut v = journal_viewer();
    assert!(v.save_to.is_none());
    assert_eq!(v.report(), Err(REPORT_NO_PATH.to_string()));
    let p = open(scan().clone());
    assert_eq!(p.report(), Err(REPORT_NO_PATH.to_string()));
    assert!(!out.exists(), "a refusal writes nothing");

    v.save_to = Some(part.clone());
    let m0 = v.view.deviation.clone().unwrap();
    let (_, top) = plate_top(&m0);
    let (post, pname) = post_side(&m0);
    let (a, b, c) = box_datums(&m0);
    assert_eq!(vug_view::deviation::command(&mut v.view, &v.model, &format!("gdt {top}=flatness:0.001")), Ok(true));
    assert_eq!(vug_view::deviation::command(&mut v.view, &v.model, &format!("gdt {pname}=position:5")), Ok(true));
    assert_eq!(vug_view::deviation::command(&mut v.view, &v.model, &format!("datum A={a} B={b} C={c}")), Ok(true));
    assert_eq!(v.report(), Ok(out.clone()), "written beside the part");
    let text = std::fs::read_to_string(&out).expect("the report reads back");
    println!("{text}");

    let map = v.view.deviation.as_ref().unwrap();
    let tag = scan_core::gdt::scan_tag(&map.basis.0);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], format!("# vugreport part.vug design=0 scan={tag}"));
    let rl = report_lines(map);
    assert_eq!(rl.len(), 3, "the frame and two callouts: {rl:?}");
    assert_eq!(lines[1..], rl.iter().map(String::as_str).collect::<Vec<_>>()[..], "the file's lines are report_lines");
    assert!(rl[0].starts_with(&format!("frame A={a} B={b} C={c} residual=")), "{rl:?}");
    assert!(rl[1].starts_with(&format!("{top} flatness=")) && rl[1].ends_with(" FAIL"), "{rl:?}");
    assert!(rl[2].starts_with(&format!("{pname} position=")), "{rl:?}");
    // The corner paints the same three lines, in order.
    let cl = corner(map);
    let at = cl.iter().position(|l| *l == rl[0]).unwrap_or_else(|| panic!("no frame line on the corner: {cl:?}"));
    assert_eq!(cl[at..at + 3], rl[..], "the corner's lines: {cl:?}");

    // The same text from scan_core's own reading of the map's basis, through the one formatter.
    let (s, design) = &*map.basis;
    let d = map.result.as_ref().expect("aligned");
    let idx = |n: &str| map.names.iter().position(|x| x == n).unwrap() as u32;
    let mut g = scan_core::gdt(s, design, d, GDT_MARGIN_MM, Tol::DEFAULT);
    let fr = scan_core::gdt::frame_of(s, design, d, [idx(&a), idx(&b), idx(&c)], GDT_MARGIN_MM, Tol::DEFAULT).expect("the box datums fix a frame");
    scan_core::gdt::in_frame(s, design, d, GDT_MARGIN_MM, &mut g, &fr); // seat fold: SR567's in_frame
    let want = vec![
        scan_core::gdt::frame_line([a.as_str(), b.as_str(), c.as_str()], fr.residual_mm),
        scan_core::gdt::callout_line(&top, "flatness", 0.001, g[idx(&top) as usize].verdict(scan_core::Kind::Flatness, 0.001)),
        scan_core::gdt::callout_line(&pname, "position", 5.0, g[post as usize].verdict(scan_core::Kind::Position, 5.0)),
    ];
    assert_eq!(text, scan_core::gdt::report_text("part.vug", 0, &tag, &want), "scan_core's formatter on scan_core's reading");
}

// VUGFACEJOURNALFAULTFIX (LEDGER SR578): the shown panel covers the frame's right quarter; the corner's lines move left
// of it (deviation::corner_origin, the one right edge the paint and the hit read), and a click on the moved fault line
// still selects its statement.

#[test]
fn the_corner_moves_left_of_the_shown_panel_and_its_fault_click_hits() {
    use vug_view::deviation::{LINE_PX, corner_origin, line_at};
    let doc = doc_core::read(&format!("{DOC}{DRILL}")).expect("the document reads");
    let mut v = Viewer::open_doc(doc, "fixture", SIZE, Preset::Una).expect("an Op's fault opens as the journal");
    v.against_journal(scan().clone()).expect("the journal measures");
    assert_eq!(corner_origin(&v.view, SIZE.0), SIZE.0, "panel hidden: the frame's right edge");
    assert!(v.key("t"), "t shows the panel");
    let x0 = vug_view::journal::panel_x0(SIZE.0);
    let right = corner_origin(&v.view, SIZE.0);
    assert_eq!(right, x0 as u32, "panel shown: its left edge");
    let lines = corner(v.view.deviation.as_ref().unwrap());
    for (i, l) in lines.iter().enumerate() {
        let t = l.to_uppercase();
        let n = 8.0 * t.chars().count() as f32;
        if n + 6.0 <= right as f32 {
            let (x, _) = line_at(right, &t, i);
            assert!(x + n <= x0, "line {i} clears the panel: {t}");
        }
    }
    let (i, line) = lines.iter().enumerate().find(|(_, l)| l.starts_with("fault line ")).expect("a fault line on the corner");
    let n: u32 = line["fault line ".len()..].split([',', ':']).next().unwrap().parse().expect("its line number");
    let rows = vug_view::deviation::corner_rows(&lines, right);
    let (k, text) = rows.iter().enumerate().find(|(_, r)| r.0 == i).map(|(k, r)| (k, r.1.clone())).unwrap();
    assert!(rows.iter().filter(|r| r.0 == i).all(|r| 8.0 * r.1.chars().count() as f32 + 6.0 <= right as f32), "every row of it clears the panel: {rows:?}");
    let (fx, fy) = line_at(right, &text, k);
    let (x, y) = ((fx + 4.0 * text.chars().count() as f32) as f64, (fy + LINE_PX * 0.5) as f64);
    assert!((x as f32) < x0, "the click is left of the panel");
    let o1 = v.view.design.journal.doc.stmts.iter().position(|s| s.id() == Some("o1")).expect("the Op");
    v.view.design.journal.cursor = 0;
    v.input(&bandy::SMessage::BrowserButton { down: true, x, y, mods: 0, surface: 0 });
    assert!(v.input(&bandy::SMessage::BrowserButton { down: false, x, y, mods: 0, surface: 0 }), "the click is taken");
    let j = &v.view.design.journal;
    println!("corner right hidden={} shown={right} fault line {n} -> row {}", SIZE.0, j.cursor);
    assert!(j.panel, "the panel stays shown");
    assert_eq!((j.cursor, j.doc.line(j.cursor)), (o1, n), "the moved fault line selects the faulted statement");
}

// VUGFACEGDTREPORTKEY (LEDGER SR575): the `report` command on the map's road (Viewer::map_command) writes the report and the
// corner names it until the next command; the header names the scan by its file name; a path map (open_against) writes
// beside its design at generation 0; scan_core's one kind token reads a kind's own name off the frame.

#[test]
fn a_report_command_writes_beside_the_part_and_a_path_map_beside_its_design() {
    use vug_view::deviation::report_lines;
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("vugfacegdtreportkey");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the fixture dir");
    let (part, design, ply) = (dir.join("part.vug"), dir.join("design.vugdoc"), dir.join("scan.ply"));
    std::fs::write(&part, DOC).expect("the part is written");
    std::fs::write(&design, DOC).expect("the design is written");
    std::fs::write(&ply, mesh_core::ply::write(&scan().mesh)).expect("the scan is written");
    let (ps, ds, ss) = (part.to_str().unwrap(), design.to_str().unwrap(), ply.to_str().unwrap());

    // The journal road: the part's report beside the part, the corner naming it once.
    let mut j = Viewer::open_scan(ps, ss, SIZE, Preset::Una).expect("the part opens with the scan measured");
    let (_, top) = plate_top(j.view.deviation.as_ref().unwrap());
    assert_eq!(j.map_command(&format!("gdt {top}=flatness:0.001")), Ok(true), "any other line is deviation::command's");
    assert_eq!(j.map_command("report"), Ok(true));
    let out = dir.join("part.vugreport");
    let text = std::fs::read_to_string(&out).expect("the report is written beside the part");
    println!("{text}");
    let map = j.view.deviation.as_ref().unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "# vugreport part.vug design=0 scan=scan.ply", "the scan named by its file");
    let rl = report_lines(map);
    assert_eq!(rl.len(), 1, "{rl:?}");
    assert_eq!(lines[1..], rl.iter().map(String::as_str).collect::<Vec<_>>()[..]);
    let said = format!("report {}", out.display());
    let cl = corner(map);
    assert_eq!(cl.iter().filter(|l| **l == said).count(), 1, "the corner names the report: {cl:?}");
    assert_eq!(j.map_command("gdt clear"), Ok(true));
    assert!(!corner(j.view.deviation.as_ref().unwrap()).contains(&said), "the next command clears the report line");

    // The path road: the design's report beside the design, generation 0.
    let mut p = Viewer::open_against(ss, ds, SIZE, Preset::Una).expect("the path road");
    assert_eq!(p.map_command(&format!("gdt {top}=flatness:0.001")), Ok(true));
    assert_eq!(p.report_command(), Ok(dir.join("design.vugreport")), "written beside the design");
    let text = std::fs::read_to_string(dir.join("design.vugreport")).expect("the report reads back");
    let pm = p.view.deviation.as_ref().unwrap();
    assert_eq!(text, scan_core::gdt::report_text("design.vugdoc", 0, "scan.ply", &report_lines(pm)));
    assert_eq!(text.lines().nth(1), Some(rl[0].as_str()), "the path road measures as the journal does");

    // The one kind token both writers read a callout under.
    assert_eq!(scan_core::gdt::kind_token(scan_core::Kind::Flatness, None), "flatness");
    assert_eq!(scan_core::gdt::kind_token(scan_core::Kind::Profile, None), "profile");
}

// VUGFACEGDTREPORTOPEN (LEDGER SR581): `report open` (on Viewer::map_command's road) reads the file `report` wrote into
// the View's sheet, painted in the panel by journal.rs's one painter; Escape closes it. `:` opens the command line when a
// map is up: its keys are the first (a typed `s` is the line's, never the save), Enter runs the line through
// map_command, a refusal keeps the line open by name, Up recalls the last line run, Escape closes.

/// A saved part (`part.vug`) and its scan (`scan.ply`) in a fresh fixture dir, opened as `--scan` opens them.
fn report_open_fixture(name: &str) -> (Viewer, std::path::PathBuf) {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the fixture dir");
    let (part, ply) = (dir.join("part.vug"), dir.join("scan.ply"));
    std::fs::write(&part, DOC).expect("the part is written");
    std::fs::write(&ply, mesh_core::ply::write(&scan().mesh)).expect("the scan is written");
    let v = Viewer::open_scan(part.to_str().unwrap(), ply.to_str().unwrap(), SIZE, Preset::Una).expect("the part opens with the scan measured");
    (v, dir)
}

#[test]
fn report_open_paints_the_file_in_the_panel_and_escape_closes() {
    let (mut v, dir) = report_open_fixture("vugfacegdtreportopen-sheet");
    let err = v.map_command("report open").expect_err("no report written yet");
    assert!(err.starts_with("report open: "), "the read's refusal by name: {err}");
    assert!(v.view.sheet.is_none(), "a refusal shows nothing");
    let (_, top) = plate_top(v.view.deviation.as_ref().unwrap());
    assert_eq!(v.map_command(&format!("gdt {top}=flatness:0.001")), Ok(true));
    assert_eq!(v.map_command("report"), Ok(true));
    assert_eq!(v.map_command("report open"), Ok(true));
    let text = std::fs::read_to_string(dir.join("part.vugreport")).expect("the report is written");
    let sheet = v.view.sheet.as_ref().expect("the sheet is shown");
    assert_eq!(sheet.lines, text.lines().map(String::from).collect::<Vec<_>>(), "the sheet is the file's lines");
    assert_eq!(sheet.lines[0], "# vugreport part.vug design=0 scan=scan.ply");
    assert_eq!(sheet.top, 0);

    // The panel paints the sheet: the shown frame differs from the same view without it only in the panel.
    let shown = raster::render(&v.model, &v.view);
    let mut closed_view = v.view.clone();
    closed_view.sheet = None;
    let closed = raster::render(&v.model, &closed_view);
    let x0 = vug_view::journal::panel_x0(SIZE.0) as usize;
    let (mut inside, mut outside) = (0usize, 0usize);
    for (i, (a, b)) in shown.rgba.chunks(4).zip(closed.rgba.chunks(4)).enumerate() {
        if a != b {
            if i % SIZE.0 as usize >= x0 { inside += 1 } else { outside += 1 }
        }
    }
    println!("sheet {} lines: {inside} panel pixels differ, {outside} outside", sheet.lines.len());
    assert!(inside > 0, "the sheet is painted in the panel");
    assert_eq!(outside, 0, "and nowhere else");

    assert!(!v.key("Down"), "two lines fit: Down does not scroll");
    assert!(v.key("Escape"), "Escape closes the sheet");
    assert!(v.view.sheet.is_none());
    assert_eq!(raster::render(&v.model, &v.view).rgba, closed.rgba, "the frame is the view's without the sheet");

    // A map with no part and no design path is refused by name.
    let mut p = open(scan().clone());
    assert_eq!(p.map_command("report open"), Err(vug_view::deviation::REPORT_NO_PATH.to_string()));
    assert!(p.view.sheet.is_none());
}

#[test]
fn a_typed_command_line_runs_the_map_command() {
    let (mut v, _dir) = report_open_fixture("vugfacegdtreportopen-line");
    let (top, name) = plate_top(v.view.deviation.as_ref().unwrap());
    let disk = v.view.design.journal.disk.clone();
    assert!(v.key(":"), "`:` opens the line while a map is up");
    assert!(v.view.entry.open && v.view.entry.text.is_empty(), "the `:` is not typed");
    let line = format!("gdt {name}=flatness:0.05");
    assert!(v.input(&bandy::SMessage::BrowserText(line.clone())));
    assert_eq!(v.view.entry.text, line, "every key typed into the line");
    assert_eq!(v.view.design.journal.disk, disk, "the typed `s` of flatness is the line's, never the save");
    assert!(v.key("Return"), "Enter runs the line");
    assert!(!v.view.entry.open, "a line run closes");
    let m = v.view.deviation.as_ref().unwrap();
    assert_eq!(m.callouts, vec![vug_view::deviation::Callout { face: top, kind: scan_core::Kind::Flatness, tol_mm: 0.05 }], "the command ran");

    assert!(v.key(":"));
    assert!(v.key("Up"), "Up recalls the last line");
    assert_eq!(v.view.entry.text, line);
    while !v.view.entry.text.is_empty() {
        assert!(v.key("BackSpace"));
    }
    assert!(v.input(&bandy::SMessage::BrowserText("gdt nosuch=flatness:1".to_string())));
    assert!(v.key("Return"));
    assert!(v.view.entry.open, "a refused line stays open");
    assert_eq!(v.view.entry.refused.as_deref(), Some("the design has no face called nosuch; give a name as the report lists it"), "named by map_command's refusal");
    assert!(v.key("x"));
    assert!(v.view.entry.refused.is_none(), "an edit clears the refusal");
    assert!(v.key("Escape"), "Escape closes the line");
    assert!(!v.view.entry.open);
    assert_eq!(v.view.deviation.as_ref().unwrap().callouts.len(), 1, "nothing else ran");

    // The line opens over a map or a sheet (VUGFACESAVEASCARET SR593) and, since EXPORT (SR1523), over a design with a
    // body, for `export <path>`: old -> new "no map: `:` opens nothing" -> it opens, and a line with no export runs the map's
    // road and is refused by name ("report: no map"), nothing written.
    let mut plain = Viewer::open_doc(doc_core::read(DOC).expect("the document reads"), "fixture", SIZE, Preset::Una).expect("the document opens");
    assert!(plain.view.design.body.is_some());
    plain.key(":");
    assert!(plain.view.entry.open, "a design with a body: `:` opens for export");
    assert!(plain.input(&bandy::SMessage::BrowserText("report".to_string())));
    assert!(plain.key("Return"));
    assert_eq!(plain.view.entry.refused.as_deref(), Some("report: no map"));
}

// VUGFACECOMMANDCARET (LEDGER SR587): the `:` line edits at a caret (sketch.rs `type_text_at` / `caret_key`, the Save As
// field's road with the caret at the end), painted by journal.rs `field_line_at`; any report file opens as the sheet
// (deviation.rs `Viewer::report_open_path`): `report open <path>` on the line, and `Viewer::open_report` with no map.

#[test]
fn the_command_line_edits_at_its_caret() {
    let (mut v, _dir) = report_open_fixture("vugfacecommandcaret-caret");
    assert!(v.key(":"));
    assert!(v.input(&bandy::SMessage::BrowserText("abcd".to_string())));
    assert_eq!((v.view.entry.text.as_str(), v.view.entry.caret), ("abcd", 4), "typing leaves the caret at the end");
    let at_end = raster::render(&v.model, &v.view);
    assert!(v.key("Left") && v.key("Left"), "Left moves the caret");
    assert_eq!(v.view.entry.caret, 2);
    let mid = raster::render(&v.model, &v.view);
    assert_ne!(mid.rgba, at_end.rgba, "the painted caret follows the caret");
    assert!(v.key("x"), "a char inserts at the caret");
    assert_eq!((v.view.entry.text.as_str(), v.view.entry.caret), ("abxcd", 3));
    assert!(v.key("Delete"), "Delete removes the char after the caret");
    assert_eq!((v.view.entry.text.as_str(), v.view.entry.caret), ("abxd", 3));
    println!("caret line {:?} at {}", v.view.entry.text, v.view.entry.caret);
    assert!(v.key("Right"));
    assert!(!v.key("Right"), "Right at the end does not move");
    assert!(v.key("\u{f702}"), "the Cocoa Left moves");
    assert_eq!((v.view.entry.text.as_str(), v.view.entry.caret), ("abxd", 3), "and is never typed");
    assert!(v.key("Home"));
    assert!(!v.key("Left"), "Left at the start does not move");
    v.key("BackSpace");
    assert_eq!((v.view.entry.text.as_str(), v.view.entry.caret), ("abxd", 0), "Backspace at the start removes nothing");
    assert!(v.key("End"));
    assert!(v.key("BackSpace"));
    assert_eq!((v.view.entry.text.as_str(), v.view.entry.caret), ("abx", 3), "Backspace removes the char before the caret");
    assert!(v.key("\u{7f}") && v.view.entry.text == "ab" && v.key("\u{f729}") && v.view.entry.caret == 0 && v.key("\u{f72b}") && v.view.entry.caret == 2, "VUGFACEFIELDKEYS (SR599): the one-char Backspace and the Cocoa Home / End reach the named arms: {:?} at {}", v.view.entry.text, v.view.entry.caret);

    // A run line recalled by Up puts the caret at its end: a typed char appends.
    while !v.view.entry.text.is_empty() {
        assert!(v.key("BackSpace"));
    }
    let (_, name) = plate_top(v.view.deviation.as_ref().unwrap());
    let line = format!("gdt {name}=flatness:0.05");
    assert!(v.input(&bandy::SMessage::BrowserText(line.clone())));
    assert!(v.key("Return"));
    assert!(!v.view.entry.open, "the line ran");
    assert!(v.key(":") && v.key("Up"));
    assert_eq!(v.view.entry.caret, line.chars().count(), "the recalled line's caret is at its end");
    assert!(v.key("9"));
    assert_eq!(v.view.entry.text, format!("{line}9"));
    assert!(v.key("Escape"));
    assert_eq!((v.view.entry.text.as_str(), v.view.entry.caret), ("", 0), "Escape clears the line and its caret");
}

#[test]
fn a_report_file_opens_as_the_sheet_with_no_map() {
    let (mut m, dir) = report_open_fixture("vugfacecommandcaret-file");
    let (_, top) = plate_top(m.view.deviation.as_ref().unwrap());
    assert_eq!(m.map_command(&format!("gdt {top}=flatness:0.001")), Ok(true));
    assert_eq!(m.map_command("report"), Ok(true), "SR571's road writes the file");
    let path = dir.join("part.vugreport");
    let text = std::fs::read_to_string(&path).expect("the report is written");
    let lines: Vec<String> = text.lines().map(String::from).collect();
    let ps = path.to_str().unwrap();

    // Opened on its own: no map, the file's lines as the sheet, painted in the panel and nowhere else.
    let mut v = Viewer::open_report(ps, SIZE, Preset::Una).expect("the report opens");
    assert!(v.view.deviation.is_none(), "no map");
    assert_eq!(v.title, "part.vugreport");
    assert_eq!(v.view.sheet.as_ref().expect("the sheet is shown").lines, lines, "the sheet is the file's lines");
    let shown = raster::render(&v.model, &v.view);
    let mut closed_view = v.view.clone();
    closed_view.sheet = None;
    let closed = raster::render(&v.model, &closed_view);
    let x0 = vug_view::journal::panel_x0(SIZE.0) as usize;
    let (mut inside, mut outside) = (0usize, 0usize);
    for (i, (a, b)) in shown.rgba.chunks(4).zip(closed.rgba.chunks(4)).enumerate() {
        if a != b {
            if i % SIZE.0 as usize >= x0 { inside += 1 } else { outside += 1 }
        }
    }
    println!("report file {} lines, no map: {inside} panel pixels differ, {outside} outside", lines.len());
    assert!(inside > 0, "the sheet is painted in the panel");
    assert_eq!(outside, 0, "and nowhere else");
    assert!(v.key("Escape"), "Escape closes the sheet");
    assert!(v.view.sheet.is_none());
    assert_eq!(v.map_command(&format!("report open {ps}")), Ok(true), "`report open <path>` needs no map");
    assert_eq!(v.view.sheet.as_ref().map(|s| s.lines.clone()), Some(lines.clone()));

    // On the map's face the typed line opens the file and closes.
    assert!(m.view.sheet.is_none());
    assert!(m.key(":"));
    assert!(m.input(&bandy::SMessage::BrowserText(format!("report open {ps}"))));
    assert!(m.key("Return"));
    assert!(!m.view.entry.open, "the line ran");
    assert_eq!(m.view.sheet.as_ref().map(|s| s.lines.clone()), Some(lines), "the typed path's file is the sheet");

    // A missing file is refused by name, nothing shown.
    let gone = dir.join("nosuch.vugreport");
    let gs = gone.to_str().unwrap();
    assert!(m.key("Escape"));
    let err = m.map_command(&format!("report open {gs}")).expect_err("no such file");
    assert!(err.starts_with("report open: "), "the read's refusal by name: {err}");
    assert!(m.view.sheet.is_none(), "a refusal shows nothing");
    assert!(Viewer::open_report(gs, SIZE, Preset::Una).is_err(), "open_report refuses it too");
}

// ---- VUGFACECONFIDENCETINT (LEDGER SR592): the confidence floor on the map's command road ----

/// `conf 4` unpairs exactly the vertices paired in the measurement whose fused weight is under 4 (scan_core
/// `deviation::floored`), paints them the unmeasured tint, names the count on the corner and keeps the statistics;
/// `conf off` restores the measurement; a malformed floor is the usage.
#[test]
fn conf_floor_tints_the_low_weight_vertices_unmeasured() {
    let mut v = open(scan().clone());
    let raw = v.view.deviation.as_ref().expect("a map").result.clone().expect("the fixture aligns");
    let paired = raw.per_vertex.iter().filter(|x| x.is_some()).count();
    let low: Vec<usize> = (0..raw.per_vertex.len()).filter(|&i| raw.per_vertex[i].is_some() && scan().confidence[i] < 4.0).collect();
    assert!(!low.is_empty() && low.len() < paired, "some but not all paired vertices sit under weight 4: {} of {paired}", low.len());
    assert_eq!(v.map_command("conf 4"), Ok(true));
    let map = v.view.deviation.as_ref().expect("a map");
    let d = map.result.as_ref().expect("still measured");
    for i in 0..raw.per_vertex.len() {
        if low.contains(&i) {
            assert_eq!(d.per_vertex[i], None, "vertex {i}: under the floor, unpaired");
            assert_eq!(map.vertex[i], colour(Shade::Off), "vertex {i}: the unmeasured tint");
        } else {
            assert_eq!(d.per_vertex[i], raw.per_vertex[i], "vertex {i}: kept as measured");
        }
    }
    assert_eq!(d.stats, raw.stats, "the statistics stay as measured");
    let line = format!("conf floor=4 unpaired={}", low.len());
    assert!(corner(map).contains(&line), "the corner names the floor: {:?}", corner(map));
    assert_eq!(v.map_command("conf off"), Ok(true));
    let map = v.view.deviation.as_ref().expect("a map");
    assert_eq!(map.result.as_ref().expect("measured").per_vertex, raw.per_vertex, "conf off restores the measurement");
    assert!(!corner(map).iter().any(|l| l.starts_with("conf ")), "no floor line after conf off");
    for bad in ["conf", "conf -1", "conf x"] {
        assert_eq!(v.map_command(bad), Err("usage: conf <floor> | conf off".to_string()), "{bad}: the usage");
    }
}

// VUGFACEPATHBESIDE (LEDGER SR594): ONE typed-path rule (journal.rs `beside`): a bare name typed on the `:` line's
// `report open <name>` and in the Save As field both land beside the opened part; a path map's anchor is its design
// document; with nothing opened a relative name is the cwd's; an absolute path is as typed.

#[test]
fn a_bare_name_is_beside_the_opened_part_for_report_open_and_save_as() {
    let (mut v, dir) = report_open_fixture("vugfacepathbeside");
    let (_, top) = plate_top(v.view.deviation.as_ref().unwrap());
    assert_eq!(v.map_command(&format!("gdt {top}=flatness:0.001")), Ok(true));
    assert_eq!(v.map_command("report"), Ok(true), "the report is written beside the part");
    let report = dir.join("part.vugreport");
    let lines: Vec<String> = std::fs::read_to_string(&report).expect("the report is written").lines().map(String::from).collect();
    assert_eq!(vug_view::journal::beside(&v, "part.vugreport"), report, "a bare name is beside the opened part");

    // `report open <bare name>` reads the file `report` wrote, not a cwd file of that name.
    assert_eq!(v.map_command("report open part.vugreport"), Ok(true));
    assert_eq!(v.view.sheet.as_ref().map(|s| s.lines.clone()), Some(lines), "the sheet is the file beside the part");
    assert!(v.key("Escape"), "Escape closes the sheet");
    assert!(v.view.sheet.is_none());

    // Save As of a bare name lands at the same rule's path.
    let want = vug_view::journal::beside(&v, "copy.vug");
    assert_eq!(want, dir.join("copy.vug"));
    assert!(v.key("Meta+Shift+s"), "the Save As field opens");
    assert!(v.input(&bandy::SMessage::BrowserText("copy".to_string())));
    assert!(v.key("Return"), "Enter saves");
    println!("beside: report {} save as {}", report.display(), want.display());
    assert_eq!(v.save_to.as_deref(), Some(want.as_path()), "{:?}", v.view.design.journal.disk);
    assert!(want.exists(), "the document is written beside the part");

    // An absolute path is as typed.
    let abs = std::env::temp_dir().join("vugfacepathbeside-abs.vugreport");
    assert_eq!(vug_view::journal::beside(&v, abs.to_str().unwrap()), abs);

    // A path map (no part: save_to None) is anchored on its design document.
    let (part, ply) = (dir.join("part.vug"), dir.join("scan.ply"));
    let pm = Viewer::open_against(ply.to_str().unwrap(), part.to_str().unwrap(), SIZE, Preset::Una).expect("the path map opens");
    assert!(pm.save_to.is_none());
    assert_eq!(vug_view::journal::beside(&pm, "part.vugreport"), report, "beside the design document");

    // Nothing opened: a relative name is the cwd's, as typed.
    let plain = Viewer::open_doc(doc_core::read(DOC).expect("the document reads"), "fixture", SIZE, Preset::Una).expect("the document opens");
    assert_eq!(vug_view::journal::beside(&plain, "x.vugreport"), std::path::PathBuf::from("x.vugreport"));
}

// VUGFACESAVEASCARET (LEDGER SR593): the `:` line opens over a face with a sheet and no map (deviation.rs `line_key`'s
// gate reads map or sheet); `report open <path>` runs there and the map's words refuse by name.

#[test]
fn the_command_line_opens_over_a_sheet_with_no_map() {
    let (mut m, dir) = report_open_fixture("vugfacesaveascaret-nomap");
    let (_, top) = plate_top(m.view.deviation.as_ref().unwrap());
    assert_eq!(m.map_command(&format!("gdt {top}=flatness:0.001")), Ok(true));
    assert_eq!(m.map_command("report"), Ok(true), "SR571's road writes the file");
    let path = dir.join("part.vugreport");
    let lines: Vec<String> = std::fs::read_to_string(&path).expect("the report is written").lines().map(String::from).collect();
    let ps = path.to_str().unwrap();

    let mut v = Viewer::open_report(ps, SIZE, Preset::Una).expect("the report opens");
    assert!(v.view.deviation.is_none(), "no map");
    assert!(v.key(":"), "a sheet with no map opens the line");
    assert!(v.view.entry.open && v.view.entry.text.is_empty(), "the `:` is not typed");
    assert!(v.input(&bandy::SMessage::BrowserText(format!("report open {ps}"))));
    assert!(v.key("Return"), "Enter runs the line");
    assert!(!v.view.entry.open, "`report open <path>` ran with no map");
    assert_eq!(v.view.sheet.as_ref().map(|s| s.lines.clone()), Some(lines), "the typed path's file is the sheet");

    assert!(v.key(":"));
    assert!(v.input(&bandy::SMessage::BrowserText(format!("gdt {top}=flatness:0.1"))));
    assert!(v.key("Return"));
    assert!(v.view.entry.open, "a refused line stays open");
    assert_eq!(v.view.entry.refused.as_deref(), Some("gdt: no map"), "the map's word refused by name");
    println!("no-map line refused {:?}", v.view.entry.refused);
    assert!(v.key("Escape"), "Escape closes the line first");
    assert!(!v.view.entry.open && v.view.sheet.is_some(), "the sheet stays");
    assert!(v.key("Escape"), "Escape closes the sheet");
    assert!(v.view.sheet.is_none());
    v.key(":");
    assert!(!v.view.entry.open, "no map and no sheet: `:` opens nothing");
}

// ---- VUGFACEDEVIATIONHELD (LEDGER SR600): the map opens beside a held statement and re-measures when its fix lands ----
// SR598's shape on the SR510 part: the post's `outer` names its centre point (NoProfile, the solid half), so journal.rs
// `regenerate` holds it with its card while deviation.rs `design` refused the whole document; now the design is the
// standing document's (the box alone), the corner names `held=post`, and the card's Tab + Return replaces the statement,
// `follow` re-measures against both solids and the held word is gone. Two roots still refuse by the first line.

/// The SR510 document with the post's `outer` on the point `c0` and a second closed loop in s2 (a fixed circle away
/// from the part, listed before c1), so the post's card offers two loops.
fn held_doc() -> String {
    DOC.replace(
        "sketch s2 o=[0 0 0] z=[0 0 1] x=[1 0 0]\n",
        "sketch s2 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint c8 sketch=s2 x=-400 y=300\ncircle c9 sketch=s2 centre=c8 r=10\nfix g8 sketch=s2 p=c8 at=[-400 300]\nradius r9 sketch=s2 circle=c9 r=10\n",
    )
    .replace("extrude post sketch=s2 outer=c1 ", "extrude post sketch=s2 outer=c0 ")
}

#[test]
fn a_held_document_opens_the_map_held_and_its_fix_re_measures() {
    let text = held_doc();
    let doc = doc_core::read(&text).expect("an outer on a point is geometry, not syntax: the document reads");
    let mut v = Viewer::open_doc(doc.clone(), "fixture", SIZE, Preset::Una).expect("SR598: the journal holds the post");
    v.against_journal(scan().clone()).expect("the map opens beside the held post");
    let post = v.view.design.journal.doc.stmts.iter().position(|s| s.id() == Some("post")).expect("the post's row");
    let line = v.view.design.journal.doc.line(post);
    let map = v.view.deviation.as_ref().expect("a map");
    let lines = corner(map);
    println!("{}", lines.join("\n"));
    assert_eq!(map.held.as_deref(), Some("post"));
    assert!(lines.contains(&"held=post".to_string()), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with(&format!("fault line {line}, post: the outline named does not close; join its ends"))), "{lines:?}");
    assert_eq!(lines.last().map(String::as_str), Some("design=journal@0 solids=1 faults=1"), "{lines:?}");
    assert!(!map.names.is_empty() && map.names.iter().all(|n| !n.starts_with("post/")), "the box alone: {:?}", map.names);
    let rms0 = map.result.as_ref().map(|d| d.stats.rms_mm).map_err(|e| format!("{e:?}"));

    // The path road opens the same held document.
    let p = Viewer::open_deviation(scan().clone(), &doc, "fixture", SIZE, Preset::Una, None).expect("the path map opens held");
    let pm = p.view.deviation.as_ref().expect("a map");
    assert_eq!(pm.held.as_deref(), Some("post"));
    assert!(corner(pm).contains(&"held=post".to_string()), "{:?}", corner(pm));

    // The card: Tab to the post's own circle, Return replaces the statement and the map re-measures.
    assert!(v.view.design.journal.select_line(line), "the post's line is a row");
    let texts: Vec<String> = v.view.design.journal.fixes_for(post).into_iter().map(|f| f.text).collect();
    assert_eq!(texts.len(), 2, "two closed loops: {texts:?}");
    let want = texts.iter().position(|t| t.contains("outer=c1 ")).expect("c1 is offered");
    for _ in 0..want {
        assert!(v.key("Tab"), "Tab walks the card");
    }
    assert_eq!(v.view.design.journal.offered().map(|f| f.text), Some(texts[want].clone()));
    assert!(v.key("Return"), "Return takes the pick");
    assert!(v.view.design.journal.faults.is_empty(), "{:?}", v.view.design.journal.faults);
    let map = v.view.deviation.as_ref().expect("a map");
    let src = map.source.as_ref().expect("a journal map");
    assert_eq!((src.generation, src.measured, src.refused.as_deref()), (1, 1, None), "the fix re-measured");
    let lines = corner(map);
    println!("{}", lines.join("\n"));
    assert_eq!(map.held, None);
    assert!(lines.iter().all(|l| !l.starts_with("held=")), "{lines:?}");
    assert_eq!(lines.last().map(String::as_str), Some("design=journal@1 solids=2"), "{lines:?}");
    assert!(map.names.iter().any(|n| n.starts_with("post/")), "the post joins the basis: {:?}", map.names);
    let rms1 = map.result.as_ref().expect("both solids align").stats.rms_mm;
    println!("deviationheld held=post solids=1->2 gen=1 rms0={rms0:?} rms1={rms1}");

    // Two roots: the box's outer on a point too; VUGFACEJOURNALHOLDMANY (SR609): both are held, no solid stands, so the map says there is no body.
    let two = doc_core::read(&text.replace("extrude body sketch=s1 outer=l1 ", "extrude body sketch=s1 outer=p1 ")).expect("reads");
    let e = Viewer::open_deviation(scan().clone(), &two, "fixture", SIZE, Preset::Una, None).err().expect("nothing stands to measure");
    assert_eq!(e, "the design has no body to measure against; draw one first", "{e}");
}

// ---- VUGFACEJOURNALHOLDMANY (LEDGER SR609): two held roots are named together and the first fix re-measures ----
// SR600's held document with a second root (`post2`, its own sketch s3, its `outer` on a point): the map opens beside
// both, the corner names `held=post,post2` and both fault lines; the post's card (the first root's) takes c1 and
// `follow` re-measures with the post in the basis and `held=post2` left.

#[test]
fn two_held_roots_name_both_on_the_corner_and_the_first_fix_re_measures() {
    let text = held_doc() + "sketch s3 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint d7 sketch=s3 x=-380 y=-300\nfix g7 sketch=s3 p=d7 at=[-380 -300]\nextrude post2 sketch=s3 outer=d7 dir=[0 0 1] length=10\n";
    let doc = doc_core::read(&text).expect("two outers on points are geometry, not syntax: the document reads");
    let mut v = Viewer::open_doc(doc, "fixture", SIZE, Preset::Una).expect("SR609: the journal holds both posts");
    v.against_journal(scan().clone()).expect("the map opens beside both held posts");
    let at = |v: &Viewer, id: &str| {
        let j = &v.view.design.journal;
        let i = j.doc.stmts.iter().position(|s| s.id() == Some(id)).expect("the row");
        (i, j.doc.line(i))
    };
    let ((post, line), (_, line2)) = (at(&v, "post"), at(&v, "post2"));
    let map = v.view.deviation.as_ref().expect("a map");
    let lines = corner(map);
    println!("{}", lines.join("\n"));
    assert_eq!(map.held.as_deref(), Some("post,post2"));
    assert!([String::from("held=post,post2"), format!("fault line {line}, post: the outline named does not close; join its ends"), format!("fault line {line2}, post2: the outline named does not close; join its ends")].map(|w| lines.iter().position(|l| l.starts_with(&w))).windows(2).all(|p| p[0].is_some() && p[0] < p[1]), "VUGFACEJOURNALHOLDREST (SR611): held= order unchanged, named first: {lines:?}");
    assert!(lines.contains(&"held=post,post2".to_string()), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with(&format!("fault line {line}, post: the outline named does not close; join its ends"))), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with(&format!("fault line {line2}, post2: the outline named does not close; join its ends"))), "{lines:?}");
    assert_eq!(lines.last().map(String::as_str), Some("design=journal@0 solids=1 faults=2"), "{lines:?}");

    // The first root's card: Tab to the post's own circle, Return replaces it and the map re-measures.
    assert!(v.view.design.journal.select_line(line), "the post's line is a row");
    let texts: Vec<String> = v.view.design.journal.fixes_for(post).into_iter().map(|f| f.text).collect();
    let want = texts.iter().position(|t| t.contains("outer=c1 ")).expect("c1 is offered");
    for _ in 0..want {
        assert!(v.key("Tab"), "Tab walks the card");
    }
    assert!(v.key("Return"), "Return takes the pick");
    let ids: Vec<String> = v.view.design.journal.faults.iter().map(|f| f.id.clone()).collect();
    assert_eq!(ids, ["post2"], "the second root still held");
    let map = v.view.deviation.as_ref().expect("a map");
    let src = map.source.as_ref().expect("a journal map");
    assert_eq!((src.generation, src.measured, src.refused.as_deref()), (1, 1, None), "the fix re-measured");
    let lines = corner(map);
    println!("{}", lines.join("\n"));
    assert_eq!(map.held.as_deref(), Some("post2"));
    assert!(lines.contains(&"held=post2".to_string()), "{lines:?}");
    assert_eq!(lines.last().map(String::as_str), Some("design=journal@1 solids=2 faults=1"), "{lines:?}");
    assert!(map.names.iter().any(|n| n.starts_with("post/")), "the post joins the basis: {:?}", map.names);
    println!("deviationholdmany held=post,post2->post2 solids=1->2 gen=1");
}

// ---- VUGFACEDEVIATIONPRB (LEDGER SR610): a .prb fused by the face itself (scan_core `fuse::fuse_prb`) ----
// One D435i frame of the bench from the orbit's azimuth 0, written as a .prb through probe_core's writer (the bytes
// tools/scan reads). A recording carries no pose, so its one frame is fused at the identity: the design is DOC moved into
// that camera's frame (each sketch's o / z / x and each extrude's dir through the inverse pose). The map's basis is the
// mesh scan_core's own road fuses from the same frame (tools/scan's defaults: voxel 4, trunc 12), and the first callout
// reads the same on both maps.

#[test]
fn a_prb_opens_against_the_part_as_scan_core_fuses_it() {
    use scan_core::fuse::recording::{self, Record};
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("vugfacedeviationprb");
    std::fs::create_dir_all(&dir).expect("the fixture dir");
    let b = fixture::bench_intrinsics();
    let k4 = [b.fx, b.fy, b.ppx, b.ppy];
    let intr = scan_core::Intrinsics::from_rect_params(b.width, b.height, k4); // what the record reads back
    let scale = DepthScale::from_micrometres(1000); // what the record's units read back
    let pose = fixture::orbit(CENTRE, 600.0, 40.0 * DEG, 0.0);
    let frame = fixture::render_depth(&Scene::bench(), &intr, scale, &pose, &Noise::D435I, 0);
    let prb = dir.join("scan.prb");
    let rec = Record::new(frame.clone(), "replay:d435i", 1000, Some(k4)).expect("the record");
    std::fs::write(&prb, recording::write(&[rec]).expect("the recording")).expect("the .prb is written");

    let inv = pose.invert().expect("a rigid pose");
    let v3 = |p: Vec3| format!("{} {} {}", p.x, p.y, p.z);
    let (o, z, x) = (inv.apply_point(Vec3::ZERO), inv.apply_vector(Vec3::new(0.0, 0.0, 1.0)), inv.apply_vector(Vec3::new(1.0, 0.0, 0.0)));
    let text = DOC
        .replace("o=[0 0 0] z=[0 0 1] x=[1 0 0]", &format!("o=[{}] z=[{}] x=[{}]", v3(o), v3(z), v3(x)))
        .replace("dir=[0 0 1]", &format!("dir=[{}]", v3(z)));
    let part = dir.join("part.vugdoc");
    std::fs::write(&part, &text).expect("the part is written");

    let mut p = Viewer::open_against(prb.to_str().unwrap(), part.to_str().unwrap(), SIZE, Preset::Una).expect("the .prb fuses and measures");
    let mut t = Tsdf::new(4.0, 12.0, Tol::DEFAULT).expect("volume");
    t.integrate(&frame, scale, &intr, &Transform::IDENTITY).expect("the frame integrates");
    let direct = extract(&t).expect("surface");
    let doc = doc_core::read(&text).expect("the moved document reads");
    let mut d = Viewer::open_deviation(direct.clone(), &doc, "direct", SIZE, Preset::Una, None).expect("the design builds");

    let map = p.view.deviation.as_ref().expect("a map");
    assert!(map.result.is_ok(), "the frame lies on the moved design: {:?}", map.result.as_ref().err());
    println!("prb: verts={} direct={}", map.basis.0.mesh.positions.len(), direct.mesh.positions.len());
    assert_eq!(map.basis.0.mesh.positions.len(), direct.mesh.positions.len(), "the vertex count");
    assert!(map.basis.0 == ScanMesh { camera: Some(Vec3::ZERO), ..direct.clone() }, "the map's basis is scan_core's own fuse of the frame"); // VUGSCANCOARSEVIEWORIGIN (SR643): the posed road carries frame 0's camera

    let face = map
        .gdt
        .iter()
        .find(|f| map.names[f.face as usize].starts_with("body/") && matches!(f.nominal, scan_core::Nominal::Plane(_)) && f.flatness_mm.is_some())
        .map(|f| map.names[f.face as usize].clone())
        .expect("a measured body plane");
    let cmd = format!("gdt {face}=flatness:100");
    assert_eq!(vug_view::deviation::command(&mut p.view, &p.model, &cmd), Ok(true));
    assert_eq!(vug_view::deviation::command(&mut d.view, &d.model, &cmd), Ok(true));
    let (lp, ld) = (corner(p.view.deviation.as_ref().unwrap()), corner(d.view.deviation.as_ref().unwrap()));
    println!("{}", lp.join("\n"));
    assert_eq!(lp.last(), ld.last(), "the first callout reads the same");
    assert!(lp.last().is_some_and(|l| l.starts_with(face.as_str()) && l.ends_with("PASS")), "{lp:?}");
}
