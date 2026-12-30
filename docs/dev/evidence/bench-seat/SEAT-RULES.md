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
