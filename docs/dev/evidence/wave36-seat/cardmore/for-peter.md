# You can see your files in a window now

You asked that everything hovered over could pop up something to give context, and that the usage screen and the file browser work
together as one thing you can use (R144, R140).

## What is new

- **There is a window.** `matrix-view <folder>` opens it. It shows the folder as a list. Rest on anything for half a second and its card opens
  by the pointer.
- **Press `u` and the same folder is shown by size.** The same cards are there. Press `r` on something and you are back in the list, with that
  thing selected. Press `u` again and the by-size view is as you left it. Double-click goes into a folder, Backspace goes out of it.
- **The card no longer waits.** For a folder of two million things there was no card at all. Now it opens at once with what is known, counts
  up while you look, and is whole after about 20 seconds. It does not move or change size while it fills.
- **"Largest" is right in very big folders.** In a folder of more than 20,000 things it named the largest of the first 20,000.
- **Counting is quicker.** It looked at every file twice; now once.
- **HDR photos look right.** They were shown grey and flat. Now they look as Chromium shows them, in the small pictures, in Facet and on web pages.
- **A photo's size is there with its first picture**, and texts saved the old Windows way (UTF-16) show their first lines.

The window cannot delete, move or change a file. It says so if you ask it to.

## The pictures

The window is a real one on a made folder, with a real pointer, on a screen that exists only inside this machine. The photos are made up.

| picture | what it shows |
|---|---|
| [window-2-folder-card.png](frames/window-2-folder-card.png) | the list, resting on a folder |
| [window-3-file-card.png](frames/window-3-file-card.png) | the list, resting on a picture |
| [window-5-by-size-card.png](frames/window-5-by-size-card.png) | the same folder by size, with a card |
| [window-6-in-the-list.png](frames/window-6-in-the-list.png) | from there to the thing in the list (`r`) |
| [window-7-back.png](frames/window-7-back.png) | and back (`u`) |
| [6-big-opens.png](frames/6-big-opens.png) | a very large folder: the card as it opens |
| [7-big-counting.png](frames/7-big-counting.png) | the same card while it counts |
| [8-big-whole.png](frames/8-big-whole.png) | the same card when it is done |
| [9-big-too-much.png](frames/9-big-too-much.png) | a folder with too much in it to count (more than four million things) |
| [10-hdr-before-after.png](frames/10-hdr-before-after.png) | an HDR photo, until now and now |

## Not done

- **Nobody has used this window on a desk yet.** On UnaOS itself it is not there yet; what it needs is written down for the bench.
- **A card stays up to ten seconds after the pointer has left the window.** The window is not told that it left.
- **Files are not opened from it yet**, and making the window larger does not make the picture larger yet.
- **The big card can end with a few empty lines.** It keeps room for what it may still have to say.
- **HDR photos have slightly coarser steps than they could.** In a smooth sky a faint banding may show.
