# Photos, scans and web pages: truer colours, more formats, quicker

This follows the thumbnail notes ([for-peter.md](../thumbheic/for-peter.md)).

## What is new

- **iPhone colours are right.** iPhones usually save in a wider range of colours, which we showed a little dull. Facet, Aether and the Finder's thumbnails now convert them. On a test picture the result matches Chromium closely.
- **Mirrored photos open.** A selfie saved as a mirror image was refused by Facet and kept its icon in the Finder.
- **Scans and faxes saved as TIFF** open in Facet and have a picture in the Finder. They had neither. A scan over 32 MB still has only its icon.
- **Icon files (.ico, .cur)** open in Facet too.
- **A large AVIF photo gets its thumbnail in 1 s**, down from 2.5 s, with 114 MB of memory instead of 182. AV1 films need less work as well.
- **Typing in a web page is lighter.** Since 1 December every letter you typed made Aether lay out the whole page again. Now it does that only when the page's design reacts to what you type.
- **Aether no longer uses an outside library for pictures.** That also removes 56 pieces of other people's code from it, out of 205.

## The frame

[frames/1-cards.png](frames/1-cards.png) shows five Finder cards at three times their size: a photo, the same photo marked as iPhone colours, the same one mirrored, a black and white scan and a colour TIFF. The pictures are made by the tests, not real ones.

## What a web page no longer shows

All of these are rare on the web. I asked Chromium about each one I could make here.

| kind of file | Chromium |
|---|---|
| TIFF | does not show it |
| .hdr, .ppm, .pgm, .tga, .dds | does not show them |
| .exr, farbfeld | not tested, I could not make one here |

A photo that is still arriving, or was cut short, still shows the part that came. For one kind of JPEG (progressive) it shows less than before.

## Tests that changed

- Four of Aether's keyboard tests expected the Tab key and the space bar to work as they did before 1 December. They now expect what Chromium does.
- One test counted the work done for two typed letters on a page that does not react to typing. That count went from 2 to 0, which is the improvement itself.

## What would help: two or three real iPhone photos

No photo from a real phone has been tried. An ordinary one, an edited one and a mirrored selfie would show whether colours, direction and mirroring come out right.

## Not done

- **A letter typed in a form inside a frame** (a page within a page) is not drawn. This is older than this work.
- **Some AVIF photos** state their wide colours in another way, which we do not convert yet.
- **The first quick picture of a camera's JPEG**, shown for a moment before the real thumbnail, is not colour converted.
- **You still cannot see the Finder changes in a window.** No window with a file list can be built on this machine.
