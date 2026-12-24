# Your folder as pictures

You asked whether this was the file browser thumbnails and the grid view, and said that keeping thumbnails quick and up to date is
something every OS struggles with. This is the grid, in the window that opened files as a list until now (`matrix-view <folder>`).

## What is new

- **Press `g`, or click the small mark at the top right, and the folder is shown as pictures.** The same again brings the list back. What you
  had selected stays selected, you stay at the same place, and an open card stays open.
- **Nothing jumps.** Before a picture is there, its place already has the picture's own shape. The picture then fills exactly that place.
- **Folders, texts, sounds and files UnaOS does not know** show a large sign of their kind. A film shows its first picture with a small
  film mark, so you can tell it from a photo.
- **Long names** lose letters in the middle, so you still see how they end. The card has the whole name.
- **It works one screen ahead**, in the direction you scroll, and only when everything on the screen is done.
- **One step of the mouse wheel moves one row.** Until now it moved the window by 3 dots, which made a long folder useless with a mouse.

## It stays up to date by itself

- **Save a photo over while the window is open, and its picture changes within about two seconds.** Of 5,000 photos exactly one
  picture is made again. The old one stays until the new one is there.
- **Files that come, go or get another name** show up the same way. What you had selected stays selected, also under its new name. If
  you delete it elsewhere, the one after it is selected, and you do not land at the top.
- **It costs next to nothing:** the window looks at the 48 files on the screen and their folder every two seconds, a fifth of a thousandth
  of a second of work. On UnaOS it will not have to look at all, because our file system can say so by itself. What that needs is
  written down for the bench.

## Opening things

- **Enter or a double click on a folder goes in. On a file it asks the program for that kind:** Facet for pictures, Stria for films and
  sounds, Tabula for texts.
- **Today none of them answers**, because this window runs on its own and starts nothing. After two seconds it says so at the bottom, for
  example "Facet opens pictures, but it is not running here." As soon as they share one line, the same key opens the file.
- A link is followed only inside the folder you opened. The window still cannot delete, move or change a file.

## How fast

A folder of 5,000 photos of 12 megapixels, on this machine while other programs kept it busy.

| | a window of 900 x 600 | 1920 x 1000 |
|---|---|---|
| the first full screen | 2.4 s for 48 | 7.9 s for 153 |
| the same, photos with a small picture inside, as cameras make them | 0.5 s | 1.3 s |
| opening the folder again | 0.1 s | 0.2 s |

Scrolling never waits for a picture. In the smaller window every frame takes 11 thousandths of a second of work at most. In the large
one a few frames of a very fast scroll take up to 25, which can show as a small stutter: that is the drawing of 150 new names at once.

## The pictures

| picture | what it shows |
|---|---|
| [1-photos.png](frames/1-photos.png) | a folder of photos |
| [2-mixed.png](frames/2-mixed.png) | a folder with everything in it |
| [3-photo-card.png](frames/3-photo-card.png) | the card over a photo |
| [4-scrolling.png](frames/4-scrolling.png) | a moment after a long scroll: the places first, then the pictures from the middle outwards |
| [5-open.png](frames/5-open.png) | Enter on a photo, two seconds later |

The window is a real one on a screen that exists only inside this machine. The photos are made up.

## Put right on the way

- **Some photos in strong colours or HDR were still shown dull.** A few programs write the colours only inside the picture itself, where we did
  not look. Now these AVIF photos follow the rule we measured in Chromium. For the iPhone kind (HEIC) we do the same, though Chromium
  cannot show those, so nothing could be compared.
- **The window could stay white until you moved the mouse.** Its first picture was sometimes sent before the window was ready for it.

## Not done

- **No file opens yet**, for the reason above.
- **A window behind others or minimised goes on looking.** It is not told that it cannot be seen.
- **Nobody has used it on a desk yet**, and it is not on UnaOS itself yet.
- **The first screen of large photos without a small picture inside is no quicker than before.** Two seconds is what making 48 of them costs.
