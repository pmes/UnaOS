# AMBERUSAGE — the interactive by-size view, frame by frame (R140: Peter's question is what the glass looks like)

These are not pictures to choose between: each frame is the STATE of the live view (`usage_core::face::Face`) after
the scripted input named on its line, painted by the core's own `paint` (the same pixels any face draws). The script
is `unaos/libs/fs/usage_core/tests/face.rs` `a_person_explores_the_volume`; every state it shows is asserted there.

The disk is the test's own 8 MiB UnaFS volume (`tests/common/mod.rs` `volume()`): a home with films, music,
pictures, a download, documents (two files with kept versions), a media folder with a three-year-old holiday film,
a Trash holding an old scan and an old project, a program under /apps.

- `frame-NN-*.png`: no words (frame 01's sha256 is pinned by the test: the picture cannot change unseen).
- `labelled-NN-*.png`: the same frames with their words, drawn by font_core (the kernel's own text engine) with the
  repo's Inter. Not pinned.
- `variant-*.png` (+ `-labelled`): the ways I would propose to show it: by kind, by age, the hidden parts as their own
  cells, inside the kept versions, files only.

Colours, every one a palette_core token: media = crispy, documents = teal, other files = violet, programs = slate,
kept versions = amber, Trash = clay, snapshots = rose, the file system's own share and "held back for safety" =
the two line greys, free = the content surface. By age: this week = moss, this month = teal, this year = amber,
longer = clay. A selected item has a dark frame with a light line inside; the pointer's item a thin dark frame.

| frame | what the person did | where the view is | the status line |
|---|---|---|---|
| frame-01-open.png | opened the by-size view of the disk: every part of it, the free space included | This disk | 6.1 MB used of 8.4 MB · 2 MB free |
| frame-02-home.png | went into home, then into una (double click) | This disk › home › una | 6 MB in this folder |
| frame-03-hover-film.png | pointed at the old holiday film: its size, its share, how long since it changed | This disk › home › una | holiday-2019.mp4 · 250 KB · 4% of this view · changed 3 years ago |
| frame-04-media.png | went into Media: the map and the list show the same three files, largest first | This disk › home › una › Media | holiday-2019.mp4 · 250 KB · 77% of this view · changed 3 years ago |
| frame-05-select-two.png | clicked the film, Cmd-clicked the song in the map: both are selected in the list too | This disk › home › una › Media | 2 selected · 295 KB |
| frame-06-list-toggle.png | Cmd-clicked the song in the list: only the film stays selected, in both | This disk › home › una › Media | 1 selected · 250 KB |
| frame-07-candidates.png | opened the outdated-first list and picked the Trash and the oldest kept version | This disk › home › una › Media | 2 picked: frees 61 KB. Nothing is removed until you confirm. |
| frame-08-back.png | pressed Esc to close the list, Back to come out of Media | This disk › home › una | 1 selected · 250 KB |
| variant-kind.png | by kind, the hidden parts where they live (Trash inside the home, versions inside their files) | This disk | 6.1 MB used of 8.4 MB · 2 MB free |
| variant-age.png | by age: changed this week / month / year / longer ago | This disk | 6.1 MB used of 8.4 MB · 2 MB free |
| variant-hidden-separate.png | the hidden parts as their own cells of the disk | This disk | 6.1 MB used of 8.4 MB · 2 MB free |
| variant-versions.png | went into Kept versions: which files keep them, and how much | This disk › Kept versions | 16 KB in this folder |
| variant-hidden-off.png | only the files | This disk | 6.1 MB used of 8.4 MB · 2 MB free |

Keys: double click or Enter goes into a folder, Back / Esc / a click on the top bar comes out; click selects,
Cmd-click toggles, Shift-click extends in the list; Delete asks to move the selection to the Trash (the Finder's
confirm, then the one Trash); `c` the outdated-first list (click picks, Delete hands the plan over); `v` a file's kept
versions; `m` by kind / by age; `h` the hidden parts: where they live / their own cells / off; `r` reveal.

## What I would call "outdated", and what I left out

Computed truthfully from the walk, each with exactly what removing it returns and whether it can be undone:
1. the Trash (each Trash whole, then each item, oldest trashed first): cannot be undone once emptied;
2. kept versions, oldest first (the order the file system itself drops them in; R138's default): cannot be undone;
3. snapshots, oldest first (what only the snapshot reaches, "at least");
4. large files not changed for a long time (the size and the age are the caller's, never fixed in the core): they
   go to the Trash first, so they can be put back until the Trash is emptied.

Left out: duplicate files (finding them truthfully means reading every candidate's contents: a cost to measure
first) and caches (nothing in the tree marks a folder as a cache). Proposed for you to rule: "rebuildable build
output" (`target`, `node_modules`, which Matrix already names as build noise).
