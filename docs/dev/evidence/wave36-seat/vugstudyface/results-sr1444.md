# SR1444 — running a study without freezing the face

VUGSTUDYFACE, commit 2 of 5.

## The seam

- The core never solves inside an input. `r` leaves ONE `study::Job` (the `StudyOut`, the limits, the document text).
- `study::execute(job, watch)` is THE run: doc_core's `solve_study_watched`, or `check_peak` for `k` / `K`.
- `Screen::progress` takes each `Progress` verbatim; `study::finish` takes the outcome and the seconds (the core holds
  no clock).
- `study::run_here` is the synchronous road: the headless witness, the tests, a single-threaded face.

vug-view src/study.rs, the WORKER:
- One std thread per job, named `vug-study`. It runs `execute` and sends each progress and the outcome on a channel.
- After every message it calls `wake`. The window fires a `SurfaceResend`, so the controller's loop pumps on its next
  turn and paints one frame.
- The watch answers `!stop`, an AtomicBool that `Viewer::pump` sets when the screen asks the stop (Escape, or `x`
  closing the screen).
- Dropping the worker sets the stop and JOINS the thread. A window closed mid-solve drops the Viewer, so no solve is
  left running detached (C7).
- THE MACHINE'S LIMITS, `vug_view::study::STUDY_LIMITS`: 5,000,000 elements and 2 GiB, set once (C7). doc_core says
  them in a refusal.
- main.rs: the window's loop installs the wake. The headless `--keys` road runs a pending job before the next key.

## Measured (dev, by name)

vugface_core tests/study_run.rs, 3 passed in 2.9 s:
- `r` gives "solving: starting (Esc stops)".
- A second `r` gives "a study is already running: Esc stops it, then r runs again", and `take_job` hands out one job.
- 152 progress lines in doc_core's words: "solving: meshing", "solving: assembling the stiffness, 27 %", ...,
  "solving: checking the peak on a coarser mesh: ...". The result is shown, and its last line reads "6246 degrees of
  freedom, solved in 1.250 s" (the seconds the face passed).
- Escape mid-assembly gives "Stopped: study t1 (line 15) was stopped while assembling the stiffness; it holds no
  result". Nothing is shown and the view still navigates.
- A stop asked before `run_here` is forwarded: it stops at the first progress.
- `x` while running closes the screen and asks the stop.
- Refusals, the cores' words plus what to change:
  - "cannot run: t1 (line 15): Unconstrained: the supports leave 6 rigid motion(s) free: free to translate in any
    direction; free to rotate about any axis through (30.000, 10.000, 1.000); add a support (fixed holds a face
    completely)";
  - "...: NoLoad: the study has no load; add a load";
  - "cannot run: TooLarge: study t1 (line 15) needs 1221 elements, past this machine's limit of 100; a coarser h asks for
    less (Enter on the study row edits h)".

vug-view tests/study_worker.rs, 3 passed in 3.2 s:
- The pump runs the lug (h 5 / 4) on its thread. 175 progress words were seen between 20 ms pumps; the result arrived
  in 3.6 s.
- `x` while the lug at h 2.5 / 8 solves: the thread returned "Stopped: ... while assembling the stiffness" 0.02 s after
  the stop, and was joined.
- Stop-then-drop, the lug at h 2.5 / 8 (18,270 DOF, about 22 s of solve in dev):
  - stopped and dropped 0.3 s in, the drop joined in 0.013 s;
  - dropped with no explicit stop, joined in 0.047 s.

## Go-reds (gored-*.txt), each run by name and reverted

- **stop-not-forwarded** (`run_here`'s watch ignores the screen's stop): the escape test fails; the job ran to its
  end.
  - The first form of this test stayed GREEN: its own watch checked the stop, so `run_here`'s forwarding was never
    exercised.
  - A stop asked before `run_here` was added.
- **second-run-allowed** (no running check on `r`): the run test fails; the refusal is never said.
- **host-stop-not-passed** (`Viewer::pump` does not pass the stop to the thread): the worker test fails; the lug ran to
  its result.
