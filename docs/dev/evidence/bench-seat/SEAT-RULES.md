# Bench seat rules (kept in the tree so a dead machine does not take them)

1. "An unpushed sha is not a deliverable" (LAWS.md, the owner's ruling of 2026-08-03) applies to the bench
   seat as to the cloud seat. The owner, 2026-12-30: "this is a simple consumer laptop that could die at any
   time so these rules should apply to bench and cloud", and of the old never-push rule: "seems like the push
   rule is more for commiting to main, no?"
2. So: the bench seat pushes its own executor branches (`exec-*`), fast-forward only, never forced. It never
   pushes `main` or a trunk; those stay the owner's.
3. A seat process pushes every live executor branch every five minutes
   (`exec/scratch/fold/pusher.sh`, list in `push-branches.txt`).
4. No work is reported finished while its tip is unpushed. Pushed does not mean reviewed: a branch is
   reviewed only when the seat says so with the sha.
5. Designs, measurements, review records and the seat's notes are committed in the tree (this folder), never
   only in scratch. Long runs save progress in committed chunks.
6. After any restart the seat lists what was lost before rebuilding.
7. A branch belongs to the session or executor that made it. Nobody else modifies it without coordination:
   no commit on it, no push of it, no reset, no delete, no merge into it. (The owner, 2026-12-30: "it should
   be obvious if another session or an executor has a branch one should not modify it without coordination.")
   The bench seat pushes only branches its own builders made in the present work (the list in
   `push-branches.txt`). Another seat's branch is read by sha, never written. An old branch whose maker is
   not this seat is listed for its owner, not pushed.

## 8. Questions for the owner go on the whiteboard, and there is one

LAWS.md: "the whiteboard holds only questions that only Peter can answer". The owner, 2026-12-30:
"it's the whiteboard file ... i only want one file. i said a file not files", and "almost every
time i have to ask for details".

The one file is `docs/dev/WHITEBOARD.md` on `exec-benchlog`. Only open questions, each whole: what
is asked, what it blocks, the background, the evidence and its limits, the options, a
recommendation. Erased when answered. The cloud seat's questions are entered there from its notes.
