# Pictures in the file browser (FINDERTHUMBS) — for Peter

You asked that images could show thumbnails, and that whatever a person hovers over could pop up something that gives
them context (R144). Here is where that stands for the file browser.

**What is built and tested.** UnaOS now has one rule for a file browser, shared by every face that draws one:

- A photo's or a film's row shows a small picture of it at the start of its name. Every other kind (a folder, a song, a
  text, an archive, a link, a special file) shows a small symbol for its kind, from one table.
- Only the rows you can see get pictures, the ones nearest the middle of the list first. While you scroll, nothing is
  made; once the list rests for 80 ms, the rows on screen fill in. A folder of 5,000 photos scrolls without ever
  waiting for a picture.
- A link and a special file are never opened. They show their own symbol, and their card says so.
- Rest the pointer (or the keyboard's selection) on a row for half a second and the same card the disk-usage view
  shows opens beside it: what the file is, where it is, how big, when it changed, what removing it frees, and its
  picture at the top. The card is the same size before and after its picture arrives. Escape closes it.
- The pictures for the browser and for the disk-usage map come from one worker and one memory cache in the app. A busy
  browser cannot starve the map of its pictures, and no picture of your files leaves the app.

**What you can see today: nothing on a desktop window yet.** On Linux the GTK window has no file list at all; its
sidebar was switched off in the code before this work. The Qt window on Linux and the macOS window both have one, but
neither can be built on the machine this was made on, so they are left for a session that can (live-browser.md
names the exact places). The frames below are the rule drawn as pixels with real pictures from the real worker. They
are not screenshots of a window.

**One question is with you:** should the browser also offer a grid view (big pictures in tiles) beside the list? The
rule for it is ready (112 px tiles, 96 x 72 pictures, the name underneath). There is no toggle until you say.

## The frames (each with a words file beside it)

| frame | what it shows |
|---|---|
| frames/list-280-mid-load.png | a photo folder just opened in a narrow list: the first pictures have come, the rest show the picture symbol |
| frames/list-280-loaded.png | the same a moment later: every photo on screen shows its picture |
| frames/list-360-mid-load.png, frames/list-360-loaded.png | the same at a wider size |
| frames/card-over-row-pending.png | resting on a photo: its card opens at once with its words, its picture on its way |
| frames/card-over-row.png | its picture arrived: the same card, the box filled |
| frames/link-and-special.png | a link named like a photo and a pipe named like a picture: their own symbols, never opened; the link's card says so |
| frames/special-file-card.png | the pipe's card |
| frames/5000-scrolling.png | flung half way down 5,000 photos: symbols only, nothing made |
| frames/5000-stopped.png | stopped: the rows on screen get their pictures |
