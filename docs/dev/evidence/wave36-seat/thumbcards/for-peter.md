# The card that pops up when you point at something

You asked that everything hovered over could pop up something to give context, and that the usage screen and the file browser work
together (R144, R140).

## What is new

- **The file browser now has the same card as the usage screen.** Rest on a row for half a second and it opens beside it. Both draw one
  card from one place, so they cannot drift apart. The usage screen already had its card.
- **The card says how large a picture or a film is**, for example "Picture (JPG), 1200 × 1600". A photo taken upright says its upright size.
- **A file that only calls itself text** no longer fills the card with rubbish. It shows its facts and no lines.
- **More photos have the right colours.** Some photos state their wide colours in a second way, which we did not read. On a test picture
  Facet's and the Finder's conversion is within 3 steps out of 255 of Chromium's. The quick picture a camera's JPEG shows first now has the right colours too.
- **A changed file can never show its old picture.** A picture is now kept for what is in the file, not for its name, so finding the right
  one is a single look and nothing has to be searched. Pictures are still kept only in memory.

## The frames

Each shows a list of files with one card open, at twice its size. The pictures are made by the tests, not real ones.

| frame | pointing at |
|---|---|
| [1-picture.png](frames/1-picture.png) | a photo taken upright |
| [2-folder.png](frames/2-folder.png) | a folder: how many things are in it and the three largest |
| [3-text.png](frames/3-text.png) | a text: its first lines |
| [4-film.png](frames/4-film.png) | a film: its first picture, its size and its length |
| [5-unknown.png](frames/5-unknown.png) | a file of a kind UnaOS does not know |

## Not done

- **You cannot see the file browser's card in a window yet.** No window with a file list can be built on this machine. The frames are drawn
  by the tests with the same code a window will use.
- **The card waits for the folder's sizes.** In a very large folder the first card comes later than half a second. In a folder of more than two
  million things it does not come at all.
- **Pictures are not kept on the disk yet.** That waits for the new file system calls. What we need from them is written down for the bench.
- **On Linux and the Mac, a renamed file has its picture made again.** On UnaOS it will keep it.
- **HDR photos** are still shown without the adjustment they need.
