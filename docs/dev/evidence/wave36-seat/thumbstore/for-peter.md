# The card, and the way from it to the file

You said: "images could show thumbnails or maybe better everything hovered over could have something pop up to give user context", and that the usage screen "should integrate with the file browser and be fully interactive".

Most of the first was already there: rest on anything for half a second and a card opens, with a small picture for a photo or a film, a waveform for a song, and the first lines of a text. This work adds what was missing.

## What is new

- **What kind of thing it is.** "Picture (JPG)", "Film (MP4)", "Folder". When UnaOS does not know a kind, the card says so.
- **Its share of its own folder**, beside its share of what you are looking at: "1.7 MB · 38% of Trip · 30% of this view".
- **From the card to the file.** Press `r` while a card shows: the file browser opens on that file's folder, with the file selected and on the screen, however far down the list it is.
- **If the file has gone meanwhile**, it says so in words, and the usage screen says it is out of date. It never shows you a different file instead.
- **The keyboard reaches every card.** Up and Down move through the list, the hidden parts of the disk included, `i` opens the card, and the card follows you.

## The frames

| frame | what it shows |
|---|---|
| [frames/1-rest-on-a-photo.png](frames/1-rest-on-a-photo.png) | resting on a photo inside a folder |
| [frames/2-shown-in-the-browser.png](frames/2-shown-in-the-browser.png) | after `r`: the photo's row, 301st of 400, selected, with the same card |
| [frames/3-a-kind-not-known.png](frames/3-a-kind-not-known.png) | a kind UnaOS does not know |
| [frames/4-no-longer-there.png](frames/4-no-longer-there.png) | the photo was deleted before `r` was pressed |

The photos are made by the test, not real ones. The pictures of them come from the real thumbnail maker.

**You cannot see this in a window yet.** No desktop window that can be built on this machine has a file list, so the frames are the screen's own drawing, saved to a file. That was already so for the file browser's pictures.

## How fast thumbnails are

Making them again on every visit is too slow for a big folder. A phone photo takes about 0.08 s, a phone film 0.5 to 1.6 s, and a camera RAW about 1 s. In a folder of 5,000 mixed files the first screen of large pictures took 6 to 8 s to fill, and coming back to it later took 5 s more, because only about 109 pictures are kept in memory.

The figures point to keeping the small picture with the file, so it is made once. That would write to your disk, which looking at files does not do today, so it is set out for a decision in [remake-cost.md](remake-cost.md). Nothing of it is built.

## Not done

- A date such as "14 December": the card says "3 days ago", because this part of UnaOS does not know your time zone.
- Opening a file from the view of a whole UnaOS disk: the file browser this connects to opens ordinary folders only.
- A picture of a PDF's first page: planned as its own piece of work.
- Picking things to remove in the outdated list is still by pointer only.
