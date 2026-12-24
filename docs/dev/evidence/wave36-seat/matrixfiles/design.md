# matrixfiles: the designs of items 1, 2 and 3 (e9ad1a224 + the cure of item 0; nothing else written)

Item 0 (SR1915, done, needs no round): the race was in the PRODUCT. A file saved between the looker's look and its open was answered "no picture", noted as
made from nothing, so it was never looked at again. Old code 3 red of 200 under load, cured 0 of 500.

ALIGN
(a) CODEX: Matrix = Files. R140 "should integrate with the file browser and be fully interactive"; R144.
(b) BP-shape-2 / BP-handlers-4 / R104: choosing, the name's rules, the line being written, the plan of a copy, its question, its words and the undo journal are
usage_core's (no_std); callers: matrix::face on a host, the UnaOS pane (owed BROWSER-CARD-UNA). Outside, each a platform arm: matrix `hands.rs` (new: the host's
disk: rename, folder, copy on a thread), face.rs (key names), browser.rs unchanged.
(c) Kept: BP-shape-2, -10 (no dependency), BP-handlers-1, -2, -4, BP-storage-14 (trash_core unchanged), and by likeness BP-storage-22 (64 steps, RAM, a copy's
undo goes to the Trash, an inverse whose thing is another now is refused). (d) LAWS 3, 5; R131, R141.

## 1. KEY-TOGGLE (SR1916)
usage_core `choose.rs` (new): ONE rule over n things, for list, grid, Trash and by size: `Choice { set of paths, anchor }`, and where the keys are (Pane's `selected()`
stays that: the row the keys are on).
  a plain arrow, a click       that thing alone      | Space, Ctrl+click   toggles it (Ctrl+Space too)
  Ctrl+arrow (and far keys)    only the focus moves  | Shift+arrow, click  from the anchor to here, and back again; with Ctrl added to the rest
  Ctrl+A                       all                   | Escape              the card first, then none, then what it did before
Drawn: chosen = today's band; the focus = a thin frame of its own, only where it differs from "the one chosen thing", so a window in which nobody uses this
is the same to the byte (the four digests of SR1859 stay). By size: rows framed likewise, a part of the disk can have the focus and not be chosen.
A chosen thing that goes leaves the choice; if none is left the neighbour is chosen, as today; renamed: followed; list <-> grid: kept.
Delete, put-back (Enter in the Trash) take all chosen, one undo step; of a folder and a thing in it (by size, Ctrl+click) only the folder. Nothing chosen: words, nothing done.
"One question's figures for the lot": READ AS: Delete asks nothing, as now; the Trash's question stays one, for all of it; no new road removes only some. RIGHT?
A lot is one look at the Trash's notes, not one a thing: `Bin::take_all(&[String]) -> (Vec<Taken>, Option<String>)`, default: `take` one by one. Measured then on 5,000.
TURNS: by size Shift+Up/Down only ever ADDED (face.rs `select`); now it shrinks too. No test pins it. usage_core face.rs's "Ctrl+A" is new.
On the wire: GTK sends Ctrl+A as `BrowserSelectAll`, Ctrl+C as `BrowserCopy`; matrix::face takes them.

## 2. RENAME and NEW FOLDER (SR1917)
usage_core `name.rs` (new): the line being written (`Line`: text, caret, what is marked; letters, Left/Right/Home/End with Shift, Backspace, Delete, Ctrl+A) drawn in the row's or cell's
place; `stem(name, folder)` (a folder: all; "a.tar.gz": "a"; ".bashrc": all); `refused(name) -> Option<words>`: empty, only spaces, ".", "..", a slash, a control sign, longer than 255 bytes,
".Trash". Enter writes, Escape leaves it, a click elsewhere writes if it can and else leaves the old name; a refusal keeps the line open with the words at the foot. The name as it is: nothing done.
  trait Hands (behind `Files::hands() -> Option<&mut dyn Hands>`, default None; every word defaults to a refusal):
    fn rename(&mut self, path: &str, name: &str) -> Result<String, String>       over nothing, in one step (bin.rs `rename_new`)
    fn new_folder(&mut self, folder: &str) -> Result<String, String>             "New folder", "New folder 2"
What a volume cannot hold comes from its own refusal, in words (ENAMETOOLONG, EINVAL, EROFS), and nothing has changed. The new folder is there before its name is written; Escape leaves it as "New folder".
Undo is one journal, `undo.rs` (new): Step = ToTrash | Renamed | Made | Copied | Moved, 64. A thing is known by its number (`Facts::id`); if another has its place, words and nothing is touched. A made folder
goes to the Trash on Ctrl+Z, whatever came into it since: NOTHING HERE REMOVES ANYTHING, the Trash's question stays the only road.
By size and the cards: `Usage::moved` as it is; a new folder by a small `Part::folder`.
FOUND, WITHIN MATRIX: `Finder::{rename,copy,mv}` ask `exists()` and then rename: they go over a link that points nowhere, and over what comes in between. They will call the same body; words and pins stay.
A name that differs in case only, on a volume that knows none (APFS, FAT): refused as taken; owed RENAME-CASE. Bandy: untouched.

## 3. COPY and MOVE (SR1918)
usage_core `carry.rs` (new). The window's own list: what was cut or copied, by path and number; it stays over folders until something else is, a cut one until it was moved.
Ctrl+V: into the folder shown. Before anything: a folder into itself, into a Trash, a thing that is gone or another now: words. Copied into its own folder: " 2" without asking. Names taken: ONE question for
the lot at the foot, painted as the Trash's: "4 of 12 things have a name that is taken here." [Keep both] [Skip them], Keep both chosen, Escape: nothing at all is done. Never merged, never over anything.
  Hands: fn carry(&mut self, what: Vec<Carry>) -> Result<(), String>   Carry { from, to folder, name, cut }; begun
         fn carried(&mut self) -> Option<Carrying>                     how far, once a frame: things, bytes, and at the end each thing with where it is, its number, its counted Part
         fn stop(&mut self)
On the thread: 1. counts (things, bytes) and asks the volume for room: too little: "It needs 3.1 GB and 1.2 GB are free.", nothing begun (R141). 2. a cut thing on the same disk is `rename_new`. 3. else a copy: into
`.matrix-copy-<pid>-<n>` in the target folder, files by descriptor from folder to folder, no link opened, no other disk entered; a link as a link; holes stay holes; times and modes last (set-uid/gid not); then
`rename_new` to its name. A file that changed while it was read: words, that thing is not copied. Pipes, devices, sockets are left out and counted. Kept: contents, times, modes. NOT kept, said in the row: owner, attributes, ACLs, names shared by hard links.
Stop (Escape while it runs) or a failure: what is whole stays and is said, the begun one is removed. THAT IS AN UNLINK: only of the `.matrix-copy-` this job made, known by its descriptor and number, by empty.rs's walk (no link, no other disk).
After a crash one can be left; it is shown like any file. While a job runs its own is not listed. One job at a time; the window closing stops and tidies.
A MOVE TO ANOTHER DISK: when the copy is whole and has its name, the original goes to ITS disk's Trash, not away: no second road that removes, and Ctrl+Z needs nothing but what is there. The foot says so. The price: that
disk is freed only when the Trash is emptied. ASKED: accepted? (Else: removed after the copy, as other systems do, and undo copies back.)
Undo: a copy's copies go to the Trash; a move moves back (over nothing).
By size: copies come with a `Part` the thread counted by walking the new thing alone (`model::build` below it): no walk of the folder.
ASKED: GTK reads the clipboard for Ctrl+V and says NOTHING when it holds no text (gtk/image_view.rs:95): paste would work only by luck. Change there: with no text it sends the key itself, `BrowserKey("Ctrl+v")`
(an empty `BrowserPaste` would delete what is marked in an Aether field: read in `Engine::paste`; Stria reads that key as paste already). Quartzite's GTK half, a few lines. Shift+Insert works in any case.

KEY HELP: the bar has no room for F2, Ctrl+Shift+N, Ctrl+C/X/V, Space. Proposed: `?` (and F1) opens a sheet over the window with every key, by where one is, from words.rs; the bar only gains " · ?: keys" where it has the
room, before the far keys. No pin turns that was found (the digests draw words as bars: if one does, I write first).
Files besides those named: usage_core window.rs (848 lines; what grows goes to the new modules), browse.rs, grid.rs, face.rs (1,296), place.rs, mend.rs, words.rs, lib.rs; matrix lib.rs, finder.rs, bin.rs, empty.rs; matrix-view main.rs (its text).
Order: 1, 2, 3, each its own commit.

## The seat's verdict: MEASURE: PASS for 1 to 3, as designed (item 0 accepted)
A right (Delete asks nothing; the Trash's question is one, for all). B accepted: only the job's own unfinished file, by the descriptor it was written through and its number, never by name; a person's file of that name
survives a stop; what a crash leaves is not swept, not silently. C accepted for now, the choice in ONE place; the foot says the space is freed when that Trash is emptied, and how much. D yes; pinned that no other window does anything new.
E yes: from the ONE key table, scrolls, Escape or ? closes; a key in the table is on the sheet, pinned.
Conditions: 1 the Finder's cure a commit of its own, a go-red on the race by a hook, who else calls it. 2 room first on the target's device; a file that changed is said, not copied half old; a folder into itself refused; names the target cannot
hold refused before anything is written. 3 one undo step a lot; a partial undo says what it did and did not. 4 Shift shrinking by size is the one rule. 5 una_face.rs compiles with Hands None.

Later, item 3. D (GTK's Ctrl+V on an empty clipboard) WITHDRAWN: the key "Ctrl+v" is a paste in Stria's editor and a keydown in an Aether page, so it was not "nothing new". In its place, asked for by the seat: the window puts what it holds
on the clipboard as text, the whole paths, one a line, by SMessage::BrowserClipboardSet, which both surfaces of quartzite already obey; so GTK has a text to say Ctrl+V with, and the window hears by it whether what it holds is still meant.
