# Thumbnails, before and after

You said keeping thumbnails quick is something every OS struggles with. Here is where ours stood and where it stands now.

## Opening a folder of 5,000 files

The time until every picture on the screen is there. Both versions were run by turns on this machine while three other programs kept all its processors busy, so all figures are slower than on a quiet one.

| folder | screen | before | now |
|---|---|---|---|
| screenshots (PNG) | a list | 4.0 s | 1.2 s |
| screenshots (PNG) | a window of large pictures | 8.6 s | 3.5 s |
| phone photos | a list | 2.0 s | 1.4 s |
| phone photos | a window of large pictures | 4.1 s | 2.8 s |

At a calmer moment the screenshots took 0.6 and 1.1 s, and the photos 0.9 and 2.1 s. The aim was under 1 second. **A window of large phone photos misses it**, unless the photos carry a small picture of their own, which is the next table.

## A photo's own small picture

Most cameras and phones put a small picture inside each photo. We now show that one at once and replace it with the real one.

| 48 phone photos with one inside | time |
|---|---|
| every place on the screen shows a picture | 0.2 s |
| every one is the real one | 2.4 s |

If a photo was edited by a program that left the old small picture inside, you see the old one until the real one arrives, a second or two later. It never stays.

We have no real camera photos to test with. These were made by the tests. A few of your own would tell us more.

## Camera RAW files

| one 24-megapixel RAW | before | now |
|---|---|---|
| time | 0.74 s | 0.006 s |
| memory | 169 MB | 2 MB |
| uncompressed ones | no picture | a picture |

We were developing the whole photograph to draw a stamp of it. Now we use the preview the camera already put there.

## Going back to a folder

| | before | now |
|---|---|---|
| pictures kept in memory | about 109 | about 436 |
| an ordinary window: screens you can go back to at once | 1 | 8 |

A file that changes is never shown with its old picture when you come back to it, even if a program puts the old date back on it.

## Other things put right

- **A large window never filled.** On a big screen only 64 pictures ever appeared, however long you waited. Now all of them do.
- **A busy computer could call a good file "no picture"**, and keep saying so. It counted time it was not being given.
- **Sounds:** Opus and Ogg files show a waveform now. A FLAC shows a coarse one; a fine one needs a small change in the sound code, which is yours to allow.
- **The outdated list on the usage screen** works from the keyboard: arrows to move, Space to pick.

## Not done

- **You cannot see this in a window yet.** No window with a file list can be built on this machine.
- **Storing the small pictures with the files,** so a folder opens complete every time. It is designed, not built, in [stored-design.md](stored-design.md). One question there is yours: may the computer fill in missing pictures by itself while it is idle? It would never write because you looked at something. It would use about 0.7 % of a photo folder's size.
