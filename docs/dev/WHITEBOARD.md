> This file is ONLY for questions that need Peter's answer. Nothing else. A question is erased
> when he has answered it; the answer lives where it is acted on.
> ONE file for both seats. The bench seat writes it; the cloud seat's questions are entered here
> from its notes, marked as theirs. Branch `exec-benchlog`, `docs/dev/WHITEBOARD.md`.

# WHITEBOARD — 2026-12-30 — 1 OPEN

---

## 1. The installer's sentence when a save is not confirmed (bench)

> The disk did not confirm that it saved everything. Do not start from it; run the install again.

**You asked:** "can it tell what failed?"

**Answer so far:** being read from the code now. The installer should know which disk, and
probably the cause: the drive refused, it timed out, it reset itself, or it was closed after
three failures. If the code can tell these apart honestly, you get one sentence per cause, each
naming the disk, and one fallback. They are shown to you here before anything is built.

**Blocks:** nothing.
