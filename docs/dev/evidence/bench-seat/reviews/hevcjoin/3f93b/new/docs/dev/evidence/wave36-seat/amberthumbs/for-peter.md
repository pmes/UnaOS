# AMBERTHUMBS — pictures for what you point at (SR1483-SR1485)

Your words (R144): "du looks good. images could show thumbnails or maybe better everything hovered over could have
something pop up to give user context".

The hover card you saw in AMBERHOVER now carries a picture of the file under the pointer. The map shows the pictures
of large photos and films in their own cells. Every sentence the card said before, it still says
([words.md](words.md) lists what is new).

## What you see

| you point at | the card shows | its cell in the map |
|---|---|---|
| a photo | its picture at the top, then its words | its picture under its name, when the cell is at least 96 x 72 px |
| a film | its first picture, its words, "Length 1:30:23" | its first picture, the same way |
| a sound | its words, "Length 3:34", and its waveform under them | as before |
| a text | its words and its first six lines | as before |
| a folder | its words (how many things, the largest, when it changed); no picture | as before |
| a link | its words and "A link to another place; it is shown here, never followed." | as before |
| a device, a pipe, a socket | its words and "A special file (a device, a pipe or a socket); it is never opened." | as before |
| a file that does not read, or is too big, or took too long | its words only; the card keeps the picture's room, so it does not move | as before |

The card appears at once with its words. The picture arrives a moment later, into room the card had already kept,
so nothing in the card moves.

In the map, a pictured cell keeps its name on a band of its colour at the top, with a thin margin of the same
colour round the picture, so you can still tell its kind by colour. The frame of a selected or pointed-at cell
is drawn in that margin, never over the picture.

## The frames (each with a words file beside it: everything the screen says)

At the two sizes the usage frames used, 960 x 600 and 480 x 320 ([frames/frames-table.md](frames/frames-table.md)):

- `map-loading-*`: the map at once, pictures on their way.
- `map-pictures-*`: the large photos and the film with their pictures; small cells and other kinds without.
- `card-picture-loading-*`, then `card-picture-*`: the same card before and after its picture.
- `card-film-*`, `card-sound-*`, `card-text-*`, `card-unreadable-*`, `card-folder-*`.

The early mock, made from real decoded files before the design passed, is in [mock/](mock/).

The frames use a test's stand-in pictures (gradients and bands): usage_core never reads a file. The real pictures
come from Matrix's worker; the mock shows real ones.

## What it costs (measured)

| file | what is read | time |
|---|---|---|
| a 17 MB, 24-megapixel photo | its whole file (no smaller decode exists yet) | 0.6 s on this machine, off the screen's thread |
| a 7 GB film whose index is at its end | 37 KB in 4 reads | 0.06 s |
| a 2-hour MP3 | 1.4 MB in 42 reads (40 short windows) | 0.02 s |
| a picture claiming 60000 x 60000 pixels | its first 256 KB only, then refused | instant |

The screen never waits. While a large picture was being made, the screen's longest wait for an answer was 1.4 ms.

## The rules it keeps

- **Only what you can see.** Pictures are made for the card and for at most 24 cells on screen, the nearest to the
  pointer first, never for the whole folder tree. In the test folder, 5 of 40 pictures were made.
- **Nothing is written.** The pictures are kept in memory only, at most 8 MB of them. Nothing goes to the disk, so
  measuring the disk does not change it. A file you edit gets a new picture; a deleted file shows none.
- **Nothing that is not a file is opened.** Pipes, devices, sockets and folders are never opened. Links are never
  followed, even one swapped in at the last moment.
- **Bounded.**
  - Per picture: at most 33.5 megapixels, a 32 MB file, 2 seconds.
  - Films: 16 MB read; sounds: 4 MB.
  - The worst single picture holds about 320 MB of memory for a moment. One is made at a time. A smaller machine
    sets lower limits.
- **No picture leaves Matrix.** The old road asked the image viewer and the player over the message bus, and they
  read whole files; it is gone.

## Owed (named, not done)

- **THUMB-POSTER-KERNEL.** On UnaOS, Quick Look picks a film's poster with the same rule thumb_core now holds. That
  rule now exists in two copies, until the kernel calls the shared one.
- **THUMB-POSTER-STRIA.** Stria's MediaPoster is a paused player whose first frame stays live so it can play. Moving
  it onto the shared rule changes how the player opens. The player's opening is being changed on the Player's own
  line right now, so this waits for that.
- **The UnaOS face.** It shows its pictures through Quick Look's roads; a vault's view has words only for now.
- **JPEG-DCT-SCALE.** A JPEG decode at a smaller size would let photos over 33.5 megapixels have pictures, and make
  every photo cheaper. Not measured yet.
- **The Finder's own list and grid.** They can use the same core.
- **A proposed sentence for CODEX's Matrix row.** It is in
  [../amberusage/proposed-clauses.md](../amberusage/proposed-clauses.md), yours to take or leave.
