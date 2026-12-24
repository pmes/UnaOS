# Choosing, naming, copying and moving, by keys or by mouse

This goes on from "The Trash, true sizes, and films that are not black". It is the same window, `matrix-view <folder>`.

## What is new

- **Choose any things you like, by keys.** The arrows choose one thing. With Ctrl they only go there, and a thin frame shows where you are. Space chooses that
  thing too, or no longer. Shift chooses everything in between, Ctrl+A everything, Escape nothing. It is the same in the list, among the pictures, by size and
  in the Trash. Delete, or putting back, takes everything chosen, and one Ctrl+Z undoes all of it. Before, this took a mouse.
- **`?` shows every key** on a sheet over the window.
- **F2 gives a thing another name**, right where it stands. The ending, such as ".jpg", is left alone unless you change it. A name that is taken or that the
  disk cannot hold is refused in words, before anything is touched. **Ctrl+Shift+N makes a folder** and lets you write its name. Ctrl+Z undoes both.
- **Ctrl+C or Ctrl+X, then Ctrl+V in another folder, copies or moves.** A move on the same disk is done at once. A copy runs while you go on working: the line at
  the foot says how far it is, and Escape stops it. Nothing is ever overwritten. If names are taken, it asks once for all of them: "Keep both" or "Skip".
  When it is stopped, or something fails, no half files are left. Ctrl+Z takes back a copy or a move.
- **The card of a film or a sound says more:** "Length 1:35 · H.264, AAC", or a song's title and "MP3, 44.1 kHz, stereo".
- **By size, a very large folder shows its largest parts one by one.** Of 100 folders with a million files, only 4 were drawn on their own before, and 96 were in one
  lump. Now it is the 64 largest. What a person sees in exchange: inside small folders, "Everything else" is larger. Going into one shows all of it.
- **Three faults cured.** A photo that was being saved at the wrong moment could stay without a picture. A photo could keep showing the small, sometimes older
  picture its camera had stored in it. And the older file commands, which Una and Lumen use too, could
  in rare cases replace a file that had just appeared under the same name; they no longer can.

## The pictures

| picture | what it shows |
|---|---|
| [1-chosen-and-where-the-keys-are.png](frames/1-chosen-and-where-the-keys-are.png) | two photos chosen by keys, and the frame where the keys are now |
| [2-every-key.png](frames/2-every-key.png) | the sheet of all keys; it scrolls |
| [3-writing-a-name.png](frames/3-writing-a-name.png) | F2: "beach" is marked, ".jpg" is not |
| [4-a-new-folder.png](frames/4-a-new-folder.png) | Ctrl+Shift+N |
| [5-copied.png](frames/5-copied.png) | three photos taken up with Ctrl+C |
| [6-names-that-are-taken.png](frames/6-names-that-are-taken.png) | Ctrl+V in another folder, where two of the names are taken |
| [7-both-are-kept.png](frames/7-both-are-kept.png) | after "Keep both" |
| [8-copying.png](frames/8-copying.png) | a copy of 12,000 files under way |
| [9-the-card-of-a-film.png](frames/9-the-card-of-a-film.png) | a film's card |
| [10-the-card-of-a-sound.png](frames/10-the-card-of-a-sound.png) | a song's card |
| [11-by-size-every-large-folder-open.png](frames/11-by-size-every-large-folder-open.png) | 48,000 files by size: each of the 40 parts is drawn |

The window is a real one on a screen that exists only inside this machine. The photos, the film and the title are made up.

## Your decision

**Moving to another disk.** The window copies, and then puts the original into the Trash of the disk it came from. So the move can be undone, but the space on the old
disk is free only once that Trash is emptied. The line at the foot says so and how much it is. The other way is to remove the original for good after the copy, as most
file managers do. I would keep it as it is. It is decided in one place in the code, so changing it is small.

The two from before still wait: the two new messages in the shared message list, and whether deleted files on Linux should also show in the desktop's own trash.

## Not done

- **A copy does not keep everything.** It keeps the contents, times and permissions. It does not keep the owner, extended attributes, access lists, or two names being
  one file.
- **If the machine stops in the middle of a copy**, a file named `.matrix-copy-…` stays there. The window shows it and does not remove it by itself.
- **Another window that shows the folder** learns of a copy only when it looks again, which it does by itself for the folder it shows.
- **On a Mac this window cannot be worked by the keyboard yet**, as before. That is how the code reads; it was not run on a Mac.
- **Artist and album of a song are not shown**, nor the title of an .m4a or .wav. The part that reads sound files does not give them yet.
- **A film with a single full picture in it that fades in stays black**, as before.
- **More picture makers at once were measured and not added.** This machine was too busy to show whether more than two help.
- **Nobody has used any of this on a desk yet**, and it is not on UnaOS itself.
