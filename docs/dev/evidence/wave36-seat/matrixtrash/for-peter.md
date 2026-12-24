# The Trash, true sizes, and films that are not black

This goes on from "Delete, undo, and a scroll that does not stutter". It is the same window, `matrix-view <folder>`.

## What is new

- **The Trash is a place in the window.** Press `t`, or click the bin at the top right. You see what is in it, where each thing was, when it went and how
  big it is. Resting on a thing shows the same card as anywhere else. Enter puts the chosen thing back.
- **You can empty it.** Press `e`. The window asks, for example: "Remove the 3 things in the Trash for good? This frees 8.3 MB and cannot be undone."
  "Keep them" is chosen. Enter, Escape, a click elsewhere, or closing the window keeps everything. To remove, press Right and then Enter, or click
  "Remove them". If something else has come into the Trash meanwhile, nothing is removed and it asks again.
- **By size stays true.** A deleted file leaves the picture at once and comes back with Ctrl+Z. "Out of date; open it again" no longer comes after a Delete.
  On a folder of a million files this takes 6 thousandths of a second. Counting everything again takes 3 to 6 seconds.
- **A film that fades in from black shows a later picture.** Before, its picture was black.
- **Page Up, Page Down, Home and End work** in the list, among the pictures, by size and in the Trash. The last of 5,000 files is one key away.
- **A new large window starts more smoothly.** Its slowest first frame took 19 thousandths of a second of work; now it takes 14. The screen stays smooth up to 16.

## The pictures

| picture | what it shows |
|---|---|
| [1-by-size-before.png](frames/1-by-size-before.png) | a folder by size |
| [2-by-size-after-delete.png](frames/2-by-size-after-delete.png) | the largest thing deleted: it is gone, and the next one is selected |
| [3-the-trash.png](frames/3-the-trash.png) | the Trash |
| [4-a-card-in-the-trash.png](frames/4-a-card-in-the-trash.png) | resting on a photo there |
| [5-one-is-back.png](frames/5-one-is-back.png) | one thing put back |
| [6-the-question.png](frames/6-the-question.png) | the question |
| [7-remove-is-chosen.png](frames/7-remove-is-chosen.png) | "Remove them" chosen |
| [8-empty.png](frames/8-empty.png) | after it (the bar says "Trash · empty" since this picture was taken) |

The window is a real one on a screen that exists only inside this machine. The photos are made up.

## Your decision

None new. The two from last time still wait: the two new messages in the shared message list, and whether deleted files on Linux should also show in the desktop's own trash.

## Not done

- **On a Mac this window cannot be worked by the keyboard yet.** Only Enter and "folder up" reach it: no arrows, no letters, no Delete, no undo. That is how the code
  reads; it was not run on a Mac.
- **A film with a single full picture in it that fades in stays black.** Most films have one every few seconds.
- **A first screen of 48 films takes 7 to 8 seconds here**, on a machine that was busy with other work. On an idle one it was not measured.
- **On a very large tree by size, only a few of the top folders are drawn one by one.** The rest is under "Everything else". It was so before.
- **By size, things that do not lie next to each other can only be chosen together with the mouse.**
- **What another window does to the Trash shows when you open the Trash again.** Nothing wrong can be removed by that: the window checks first.
- **Nobody has used any of this on a desk yet**, and it is not on UnaOS itself.
