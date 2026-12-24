# Delete, undo, and a scroll that does not stutter

This goes on from "Your folder as pictures". It is the same window, `matrix-view <folder>`.

## What is new

- **Delete works, and nothing is lost.** Press Delete on a file or a folder, in the list, among the pictures or by size. It goes to the Trash, and
  the line at the bottom says so.
- **Ctrl+Z puts it back** exactly where it was, with the same date. You can go back up to 64 steps, also after you have gone to another folder.
- **The window cannot destroy a file.** It can only move things to the Trash and put them back. If a new file has taken the old name
  meanwhile, nothing is written over: the window says so and tells you where the Trash is.
- **A very fast scroll through thousands of photos no longer stutters in a large window.** The slowest moment took 25 thousandths of a second of
  work; now it takes 13. The screen stays smooth up to 16. In the fastest scrolls some names appear a moment after their pictures' places.
- **The window is no longer white at the start.** It asks for its picture by itself.
- **A text opened in Una's file list now opens in Tabula.** Before, only pictures reached a program.

## The pictures

| picture | what it shows |
|---|---|
| [1-before-delete.png](frames/1-before-delete.png) | a photo is selected |
| [2-in-the-trash.png](frames/2-in-the-trash.png) | after Delete: the next one is selected |
| [3-back.png](frames/3-back.png) | after Ctrl+Z |
| [4-name-taken.png](frames/4-name-taken.png) | another file has its name now: nothing is written over |
| [5-by-size.png](frames/5-by-size.png) | Delete by size |

The window is a real one on a screen that exists only inside this machine. The photos are made up.

## Your decision

1. **May the shared message list (bandy) get two new messages?** They only add; nothing that exists changes. With them the card closes as soon as the
   pointer leaves the window (today after ten seconds), a hidden window stops checking the disk, and a touchpad is no longer mistaken for a mouse
   wheel. The exact text is in for-bench.md, point 6. Nothing of it is built until you say yes.
2. **On Linux, should deleted files also show in the desktop's own trash?** Today they go to a folder named `.Trash` in your home folder, as on
   UnaOS, and the desktop does not know about it.

## Not done

- **The Trash cannot be emptied from this window.** It can only be opened as a folder.
- **By size, a deleted file stays drawn** until you open that view again. The view says that it is out of date.
- **On a Mac the Delete key still goes up one folder.** On a Mac that key has another name.
- **A file on another disk goes to a `.Trash` on that disk.** Where that is not allowed, the file stays and the window says why.
- **Films, sounds, texts and pictures still do not open from this window when it runs alone.** It asks the right program, but the programs do not share
  one line between them yet.
- **Nobody has used any of this on a desk yet**, and it is not on UnaOS itself.
