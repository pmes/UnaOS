# AMBERHOVER — the hover card, frame by frame (Peter, R144: "everything hovered over could have something pop up to give user context")

Each frame is the live view's state after the person rested the pointer (the face's clock passed the dwell) and, for
media, after the face's preview hook answered: drawn by usage_core's own `paint`, words by font_core with the repo's
Inter. The previews here are a TEST hook's synthetic pictures (a gradient for a photo, bands for a film's first
picture): on the host Facet and Stria answer it, on UnaOS Quick Look's own roads (design-amberhover.md).

- `card-picture-pending.png` then `card-picture.png`: the SAME card before and after the picture arrives (the box is
  reserved at the top, the rectangle does not move).
- A picture and a film show their picture at the top (the picture is the context); a sound and a text show their
  facts first.
- Placement: the card opens beside what it describes, never covers it when there is room, never leaves the view.

| frame | what the person did | the card |
|---|---|---|
| card-picture-pending.png | rested on a photo: the card at once, its picture still on its way | photo.jpg — In /home/una/Media / 29 KB · 9% of this view · under 1% of the disk / Changed 3 days ago / Frees 29 KB once the Trash is emptied. |
| card-picture.png | the picture arrived: the same card, the box filled | photo.jpg — In /home/una/Media / 29 KB · 9% of this view · under 1% of the disk / Changed 3 days ago / Frees 29 KB once the Trash is emptied. |
| card-film.png | rested on the old holiday film: its first picture, its length, what removing it frees | holiday-2019.mp4 — In /home/una/Media / 250 KB · 77% of this view · 3% of the disk / Changed 3 years ago / Frees 250 KB once the Trash is emptied. |
| card-sound.png | rested on a song: its length | song.mp3 — In /home/una/Media / 45 KB · 14% of this view · 1% of the disk / Changed 20 days ago / Frees 45 KB once the Trash is emptied. |
| card-text.png | rested on a text file with kept versions: its first lines | notes.txt — In /home/una/Documents / 29 KB · 44% of this view · under 1% of the disk / Changed today / +2 kept versions holding 8 KB / Frees 29 KB once the Trash is emptied. |
| card-folder.png | rested on a folder: how many things, the largest, when it changed | Documents — In /home/una / 74 KB · 1% of this view · 1% of the disk / 3 items / Largest: notes.txt 29 KB (39%), draft.odt 21 KB (28%), report.pdf 16 KB (22%) / Changed between 40 days ago and today / Frees 74 KB once the Trash is emptied. |
| card-list-row.png | rested on a row of the list: the same card, opening over the map | Films — In /home/una / 3.7 MB · 62% of this view · 44% of the disk / 3 items / Largest: film-0.mkv 1.6 MB (44%), film-1.mkv 1.2 MB (33%), film-2.mkv 823 KB (22%) / Changed between 50 days ago and 10 days ago / Frees 3.7 MB once the Trash is emptied. |
| card-kept-versions.png | rested on the kept versions: what they are, and how to get the room back | Kept versions — Earlier contents of your files, kept when a file was saved over. They hold 16 KB. You can remove them, oldest first, from the list of things you could remove; once removed they cannot be brought back. |
| card-edge-top-left.png | the pointer near this corner: the card opens where it fits, off the thing it describes | Films — In /home/una / 3.7 MB · 62% of this view · 44% of the disk / 3 items / Largest: film-0.mkv 1.6 MB (44%), film-1.mkv 1.2 MB (33%), film-2.mkv 823 KB (22%) / Changed between 50 days ago and 10 days ago / Frees 3.7 MB once the Trash is emptied. |
| card-edge-top-right.png | the pointer near this corner: the card opens where it fits, off the thing it describes | Downloads — In /home/una / 627 KB · 11% of this view · 7% of the disk / 1 item / Largest: installer.dmg 619 KB (99%) / Changed 6 months ago / Frees 627 KB once the Trash is emptied. |
| card-edge-bottom-left.png | the pointer near this corner: the card opens where it fits, off the thing it describes | film-1.mkv — In /home/una/Films / 1.2 MB · 21% of this view · 15% of the disk / Changed 30 days ago / Frees 1.2 MB once the Trash is emptied. |
| card-edge-bottom-right.png | the pointer near this corner: the card opens where it fits, off the thing it describes | old-project — In /home/una/.Trash / 33 KB · 1% of this view · under 1% of the disk / 2 items / Largest: a.txt 16 KB (50%), b.txt 8 KB (25%) / Changed 10 months ago / Removing it frees 33 KB. This cannot be undone. |
