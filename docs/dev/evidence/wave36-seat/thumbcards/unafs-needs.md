# For the bench: what stored thumbnails need from UnaFS

From the hover card arc (LEDGER SR1787). The design of the slot itself is SR1612's and is not changed here
([stored-design.md](../thumbfast/stored-design.md)). This is only what the caller now expects.

The caller exists: `thumb_core::Store` (unaos/libs/media/thumb_core/src/store.rs), no_std, with an in-memory filling in use today.
A UnaFS filling answers the same calls.

| # | need | why |
|---|---|---|
| 1 | From one stat, with no read of the contents: the volume's id, the inode, and a number stamped whenever the CONTENTS change (SR1612's `data_generation`) | This is the key. Fresh is then one lookup and nothing is scanned for stale pictures. The number must not move on a rename, a move or an attribute write, or a renamed file loses its picture. It must move on every write, truncate, replace and restored version. |
| 2 | `derived(inode, class)`: the kept picture's bytes, or none, through the same right-to-read check as the file | `class` is three numbers, box width, box height and rule version. A picture kept under another class must read as none. |
| 3 | `set_derived(inode, seen, class, bytes)`: refused, changing nothing, when the contents number is no longer `seen` | A picture can take a second to make. The file may be saved meanwhile. |
| 4 | The picture leaves with the contents: replacing the contents takes it away (or into the kept version), deleting the file frees it | Then an old picture cannot stand beside new contents, whoever forgot to check. |
| 5 | A way to hear that a folder or a file in it changed: the volume's own feed, for a folder a window shows, of "these files' contents number moved" and "this folder's entries moved" (or, short of a feed, number 1 from one stat of the folder and of each file on the screen) | A window keeps what it shows true while files change under it (BROWSER-FRESH, SR1832). A host has to look every 2 seconds; with this the UnaOS face looks at nothing over and over. The question it answers is `usage_core::fresh::Changes::since`. |

The caller may be told "not kept" at any time and carries on; it never needs a write to succeed. It never writes on a volume that is
not UnaFS.

Sizes, measured before (SR1641): 2 to 7 KB each as a JPEG of 160 x 120, 14 to 47 KB as a PNG.

Until then a host's inode and ctime stand for number 1. A ctime also moves on a rename or a change of permissions, so on a host such a
file's picture is made again. That is a cost, never a wrong picture.
