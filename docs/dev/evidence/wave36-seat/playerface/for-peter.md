# Stria's player now runs on the editor's engine: what a person will notice (PLAYERFACE, SR1453–SR1458)

The media player (a file you open, or video a web page plays) no longer has a decoder, scheduler or mixer of its own.
Every picture and every sound now comes from the same engine the editor uses. One engine, as R104 asks: the player stays,
and the engine sits beside it.

## What you will notice

- **A file with an edit list plays the whole list.** A video or sound file whose edit list has several parts now plays
  all of them, in the list's order. Before, only the first part played. Where a part runs at another speed or backwards
  (a 2x or reversed edit), it plays that way too, at the file's own frame rate.
- **Video on a web page that runs out of data waits.** When a streamed video reaches a gap, or the end of what has
  arrived, the picture holds and the sound stops until more arrives. The page gets its "waiting" event, then "playing"
  when it moves on. Before, the player ran its clock on through a gap, playing silence, and lost what the gap later
  brought.
- **Some files are now refused when you open them, with the reason**, where they used to fall back to the old player:
  - a sound track with more than 8 channels;
  - an AIFF file with 4 or more channels;
  - a video track that states no picture size and needs its real decoder to find one.

  The message names the reason ("no playable track: the player's engine refuses it: ..."). None of the files in today's
  tests was affected.
- **An edit-listed file starts at once:** its first picture is on screen on the first refresh, with no lead-in.

## What you will not notice

- Every picture, every sample you hear, and every tick of an ordinary file are exactly what the old player gave:
  - 1,000 recorded lines of the old player's output, files with and without sound, seeks and planes, all equal;
  - 217 lines of a streamed web video, all equal.
- The level meters read the same, except where a loud frame sat exactly on a 50 ms boundary of a 44.1 kHz or 22.05 kHz
  file. That frame is now counted in the window its time is in (SR1497; up to 0.48 dB in one window).
- **Cost:**
  - Pictures cost the same: 0.93x–1.01x of the old player's CPU per second of video.
  - Seeking is faster: about half to three quarters of the time.
  - A WAV file's sound costs a little more (1.4x of almost nothing: about 0.1% of one core).
- Sound past full scale still reaches the speakers unclamped, as before; the system's audio output is where it clips.

## One correction to an earlier report

The speed comparisons first sent with stages 1–3 measured the new player against itself (a mistake in the test setup).
They are kept and marked void. The corrected measure is in sr1504-budget.md and in this stage's budget, and the player
meets the budget by it.
