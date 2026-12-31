> This file is ONLY for questions that need Peter's answer. Nothing else. A question is erased
> when he has answered it; the answer lives where it is acted on.
> ONE file for both seats. The bench seat writes it; the cloud seat's questions are entered here
> from its notes, marked as theirs. Branch `exec-benchlog`, `docs/dev/WHITEBOARD.md`.

# WHITEBOARD — 2026-12-31 — 3 OPEN

---

## 1. Should your typing go ahead of a running build (bench)

The compiler runs inside UnaOS as a Linux program. When a build uses every
core, a key press or a redraw waits its turn behind it.

**The question:** may typing, drawing and the mouse always go first, ahead
of build work? macOS, Windows and Linux desktops do this. No core is set
aside. A build runs a little slower while you type.

It is asked because of your ruling of 2026-08-19, "No reserving cores by
policy", which took an earlier rule of this kind out.

## 2. How much memory does the laptop have (both seats)

That model was sold with 8 or 16 GB. One compiler job needs about 3 GB, so
the answer decides how many build jobs can run at once on it.

## 3. Delete six old run folders (bench)

They are old test runs under `exec/scratch/`, about 40 GB. Deleting them
cannot be undone. Nothing running uses them.
