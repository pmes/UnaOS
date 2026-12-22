# Thumbnails: PDFs, more films, and quicker phone photos

## What is new

- **A PDF shows its first page.** You see the real page or the ordinary file icon, never part of a page and never a blank sheet. A page of text takes about 0.03 s, a scanned photo of a page about 0.08 s.
- **Phone films (HEVC) and AV1 films have a picture.** The file browser could not open these by itself before.
- **Large phone photos fill a window two to three times as fast.**
- **UnaOS can write a JPEG.** Exporting a photo as JPEG used to answer "not yet".
- **A film in a Matroska file** (.mkv, .webm) reads about half a megabyte for its picture. It used to read up to eight.

## Opening a folder of 5,000 phone photos

The time until every picture on the screen is there, with other programs keeping this machine busy.

| screen | before | now, three runs |
|---|---|---|
| a list | 0.9 s | 0.35, 0.5 and 0.6 s |
| a window of 48 large pictures | 2.1 s | 0.7, 0.9 and 1.5 s |
| a large window of 153 | 7.6 s | 1.6, 2.3 and 2.4 s |

The aim was under one second for the window of 48. Two of the three runs made it.

**What this costs:** the small picture of a large photo is made from a little less colour detail than before. That is the picture you end up with; no better one follows. On nine test pictures the average difference was less than 1 step out of 255. The worst single dot was off by 56, on the edge between two pure colours of a test card. Frame 3 shows both. Opening the photo itself is not affected.

## The frames

| frame | what it shows |
|---|---|
| [frames/1-pdf-before-and-now.png](frames/1-pdf-before-and-now.png) | a letter that does not carry its own font: as it would have been, then now; a scanned picture: as it would have been, then now |
| [frames/2-stored-as-png-and-as-jpeg.png](frames/2-stored-as-png-and-as-jpeg.png) | one thumbnail as a PNG (47 KB) and as a JPEG (7 KB) |
| [frames/3-photo-exact-and-thumbnail.png](frames/3-photo-exact-and-thumbnail.png) | the exact small picture beside the quicker one, twice |
| [frames/4-films-that-had-none.png](frames/4-films-that-had-none.png) | the HEVC and the AV1 film |

Everything is three times its real size. The pictures are made by the tests, not real ones.

## Storing thumbnails

Pictures kept with their files would now take 2 to 7 KB each instead of 14 to 47. Storing them is still a design, waiting for the new file system calls.

## Not done

- **You cannot see any of this in a window yet.** No window with a file list can be built on this machine.
- **Photos saved as HEIC**, which many phones do, still have no picture. The way is written down in [heic-design.md](heic-design.md). It needs a few real photos to check against, and two or three of yours would do.
- **A PDF over 32 MB**, a dozen scanned pages for example, keeps its icon. So does a page with a kind of pattern we cannot draw yet.
- **A 4K phone film takes 1.5 to 2 s** for its picture.
- You cannot choose the quality of an exported JPEG. It is set for photographs.
