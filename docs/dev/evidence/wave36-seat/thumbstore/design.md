# USAGE-HOVER design (SR1594 core, SR1595 matrix) — exec-rmbp-thumbstore @ 544e84121 — executor thumbstore

## TODAY (ran usage_core tests card 8/8 and cells 9/9 at the cut; read card.rs, face.rs, browse.rs, matrix usage.rs/thumbs.rs)
ALREADY BUILT, kept: resting 500 ms on a cell or list row (or `i` on the selection) shows ONE card (card::content /
layout / place / paint): name, "In <folder>", size, "% of this view", "% of the disk", "Changed <ago>", versions,
Trash, what removing frees; picture / film poster / sound strip from thumb_core through matrix ThumbService; a text's
first six lines; pictures inside cells >= 96x72. The browser rule (browse.rs) shows the SAME card (row_card ->
content_of_entry -> card::paint): step 3's "one card, two callers" is SR1498's, not mine.
MISSING against R144/R140 as briefed:
 M1 no KIND line. M2 no share of the item's own FOLDER (nested cell: only "of this view"). M3 `r` reveals the
 selection only, not the item whose card shows. M4 nothing receives a reveal: Routed::Reveal{path, folder} has no
 consumer. M5 Up/Down close a key-opened card. M6 PDF has no picture (thumb_core: picture, film, sound).

## ALIGN
(a) Matrix (Files): the by-size view and the browser rule; words are Amber Bytes'. (b) core = usage_core (no_std);
callers: matrix UsageView (host) and the browser rule; UnaOS face links the same core (owed already, kernel).
Face-only: Finder::reveal (std listing through matrix_core::list_dir). (c) BP-shape-2, BP-handlers-1,-2,-4,-9 kept,
none changed. (d) LAWS 0, 3, 5, 8.

## BUILD
SR1594 usage_core:
 - words::kind_line(name, NodeKind): "JPEG picture", "MP4 film", "FLAC sound", "PDF document", "Folder", "Link",
   "Special file"; from type_core::by_extension, one table; an unknown extension "ODT file", none "File". First fact
   line of content() (Dir and file_lines) and of content_of_entry.
 - parent share: "44% of Documents" put before "of this view" only when the item's parent folder is not the level
   shown (at the level itself the two are one number). Denominator: the parent node's blocks.
 - face: `r` -> the card's item first, else the selection. Up/Down with a key-opened card moves the selection and
   the card follows.
 - browse::reveal(rows, path, mode, view) -> Option<(row, scroll)>: the row, and the scroll that centres it (clamped;
   unchanged when already whole on screen); Browse::reveal(row, ms) = scrolled + focus, so its card opens by the dwell.
SR1595 matrix: Finder::reveal(path) -> Result<Revealed{listing, rows, row}, FsOutcome>: the EXISTING list() of the
 folder, the item found in it; deleted since the scan = refused in words, never a neighbour. Vault view: owed (the
 Finder lists a host root only), refused in words.
DATES: kept relative ("Changed 3 days ago"). A calendar date needs a time zone the core does not have. Owed CARD-DATE.
PINS old -> new: PINNED_NOTES / FOLDER / TRASHED and the film's facts gain the kind line (and share where nested);
 premove.sha: card frames only, each named; every frame without a card byte-identical.
TESTS: kind per type; parent share nested / at level; r from the card, from the selection; reveal in list and grid,
 at both ends, deleted item; card follows Up/Down. Go-reds: parent share over the level; r ignoring the card; reveal
 unclamped; reveal of a missing item answering row 0. SR1545-family scroll tests by name. Frames #[ignore] release.

## FOR THE SEAT TO RULE
Q1 PDF first page as a thumb_core kind: pdf_core has Page::render, but it needs caller fallback fonts and brings
 svg/font/tls cores into thumb_core. I measure its cost in SR1593 and recommend its own arc (THUMB-PDF), not here.
