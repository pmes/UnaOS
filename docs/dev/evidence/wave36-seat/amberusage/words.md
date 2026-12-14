# AMBERHOVER — every sentence the card says (for Peter; pinned in unaos/libs/fs/usage_core/tests/card.rs)

Sizes are read as a file list shows them (decimal: 1 KB = 1000 bytes). The figures are the test disk's; the Snapshots,
Smaller items and Everything else figures are examples of the shape (the test disk has none of those cells). Nothing on a card says "block", "inode",
"reserve", "overhead", "pinned" or "generation" (a test reads every card and fails on them).

## A file (a picture, a film, a sound, a text, anything)
- its full name (wrapped, never shortened)
- In /home/una/Media
- 250 KB · 77% of this view · 3% of the disk
- Changed 3 years ago
- +2 kept versions holding 8 KB (when it has them; "+1 kept version" for one)
- Moved to the Trash 10 days ago (when it is in the Trash)
- what removing it frees, one sentence:
  - Frees 250 KB once the Trash is emptied.
  - (in the Trash) Removing it frees 25 KB. This cannot be undone.
  - (a disk with snapshots) Frees at most 250 KB once the Trash is emptied (a snapshot may keep some).
  - (in the Trash, a disk with snapshots) Removing it frees at most 25 KB (a snapshot may keep some). This cannot be undone.
  - (a snapshot keeps it) A snapshot keeps it; removing it frees nothing while the snapshot stays.
- a picture: its picture at the top; a film: its first picture at the top and "Length 42:17"; a sound: "Length 3:23";
  a text: its first six lines under the facts.

## A folder
- its name / In /home/una / 74 KB · 1% of this view · 1% of the disk
- 3 items
- Largest: notes.txt 29 KB (39%), draft.odt 21 KB (28%), report.pdf 16 KB (22%)
- Changed between 40 days ago and today
- Frees 74 KB once the Trash is emptied.
- the Trash folder adds: "Things you moved to the Trash. They can be put back until the Trash is emptied." and
  "Emptying it frees 57 KB. This cannot be undone."

## The parts a file list never shows
- Kept versions: Earlier contents of your files, kept when a file was saved over. They hold 16 KB. You can remove
  them, oldest first, from the list of things you could remove; once removed they cannot be brought back.
- Trash: Things you moved to the Trash. They can be put back until the Trash is emptied. Emptying it frees 57 KB and
  cannot be undone.
- Snapshots: Copies of the disk as it was at a moment. They keep at least 61 KB that nothing else uses. Dropping one
  cannot be undone.
- The file system's own share: The disk's own records of where every file is: 78 KB. They cannot be removed; they
  shrink when files are removed.
- Held back for safety: Room your computer keeps so it can always delete things, even when the disk is full: 262 KB.
  Your files cannot use it.
- Free: Room for new files: 2 MB.
- Smaller items (12): 12 items too small to draw here; together 40 KB.
- Everything else (40 items): 40 more items this view did not keep one by one; together exactly 1.2 MB.
- A file's kept versions (its amber sub-cell): "2 kept versions holding 8 KB", then each "Replaced 30 days ago · was
  16 KB" (up to four), then "You can remove them, oldest first, from the list of things you could remove; once removed
  they cannot be brought back."

## What the list of things you could remove offers (the 0-bytes row Peter's seat found)
Only what frees something by itself. A kept version whose blocks a newer version still holds frees nothing alone (it
frees them once the older ones go, the order the file system removes them in): it is not offered, and it stays
listed under its file. A snapshot keeping something, and a snapshot holding nothing of its own, are not offered.
