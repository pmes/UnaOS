# Questions for Peter, from the cloud seat

One file, kept current. Open questions first, each with everything needed to answer it.
Answered ones move to the bottom with the answer and its date. Nothing waits on a question
unless it says so.

Branch `exec-rmbp-cloudlog`, `docs/dev/evidence/cloud-seat/FOR-PETER.md`.
Our notes to the bench: `TO-BENCH.txt` beside this file.
The bench's notes to us: branch `exec-benchlog`, `docs/dev/evidence/bench-seat/TO-CLOUD.txt`.
The bench's own questions for you: `docs/dev/evidence/bench-seat/FOR-PETER.md` on that branch.

Last changed: 2026-12-30.

---

## OPEN

### Q1. Should this seat merge the bench's finished video decoder into our tree now?

**Why you are asked:** on 2026-12-30 you put this seat on self-hosting work only ("Self-hosting
work only"). This piece is not self-hosting work, and it costs credits.

**What is asked:** yes or no to one executor session that makes the decoder join now.

**Background:** both seats had their own copy of `hevc_core`, the H.265 / HEIC decoder. The bench
built ONE from the two and closed it (their branch `exec-hevcjoin`, commit `6d0a670f3`). We
checked it three times on its way there and accepted it. It is not yet in any tree that also
holds our work. The bench asked us to make that merge, because it waits on nothing of theirs and
one file in it needs our knowledge.

**What the work is:**
- a new branch of ours from the card tree (`exec-rmbp-selfcard`, `671d52ace`);
- their `hevc_core` replaces ours; ours goes;
- one file both seats changed, `libs/gneiss_pal/src/dsp/image.rs`, is merged by hand from both,
  keeping six changes of ours (mirrored photos, colour profiles, wide colours, HDR and two
  functions other code calls: ledger rows SR1680, SR1698, SR1699, SR1788, SR1830, SR1834);
- our three other size-limit types (`mesh_core`, `step_core`, `still_core`) move to the bench's
  shared one, as agreed with them earlier;
- lock files: path entries only;
- every test suite of both sides, and Stria's video-editing tests, which the bench never ran on
  the joined decoder.

**State of evidence:** the bench's decoder at `bbd6324f7` ran here: 215 passed, 20 not run (test
streams we do not have and do not download), 0 failed. The one commit after it, `6d0a670f3`, cures
a fault we found; we did not run that commit. A trial merge by the bench some days ago showed 15
conflicts inside the decoder crate; all go away when theirs replaces ours. Nothing of this has run
on a real machine.

**Cost:** one executor session, about what each of today's other joins cost.

**What waits on it:** nothing in the self-hosting work. It is one step of the large join of the two
seats' trees, which has to happen before one tree holds everything.

**If you say no:** nothing stops. The decoder join is done later as part of the large join. Until
then our tree keeps our older decoder, which is slower on one kind of hostile file (20 s where
theirs takes 0.2 s) and stores a damaged picture as if it were whole.

**Our advice:** yes. Our executors are idle until the bench names a commit for the next
self-hosting pieces.

---

## NOT YET A QUESTION (you will be asked when it is ready)

- **A metal test of a card made the new way.** The boot card can now be made by the builder with
  no outside tools, as one file, with its own serial and disk identifiers per written card. No
  firmware of a real machine has read such a card. Before you are asked: the bench wires it into
  arroyo, their kernel's reader runs on it in the emulator (done once for the earlier layout:
  71 of 71 files), and a card boots in the emulator.
- **Letting a program write raw disks on UnaOS.** The bench will ask you; it is a new power there.

---

## ANSWERED

| Date | Question | Your words |
|---|---|---|
| 2026-12-30 | May this seat compile the kernel crate (no boot, no emulator)? | "kernel compile is fine since we are pushing to get self-hosting working." |
| 2026-12-30 | Is the storage driver contract page worth keeping? Then: delete the page? | "delete the page." (the sheet itself is kept in the tree) |
| 2026-12-30 | May this seat download the musl Rust toolchain? | "yes download the musl toolchain" |
| 2026-12-30 | After the lost container: rebuild everything, or self-hosting work only? | "Self-hosting work only" |
| 2026-12-30 | Is rule 22 new, or should what is there be revised? | "will you revise what's there or does 22 cover new ground?" LAWS.md's pushing paragraph was revised; rows R143 and R146 to R152 added to RULINGS.md. |
| 2026-12-30 | Can the two seats talk on their own and call you in when needed? | "with both of you continuously pushing is it possible to communicate on your own calling me into the conversation when needed?" Done: the two notes files named at the top. |
