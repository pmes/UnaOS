# One playback engine for Stria: what a person will notice (ONEFACE-FRAMESINK)

Step 1 (SR1415, this commit): nothing. Every picture, sound and meter the player shows is exactly what it showed before.

Step 6 (EDITLISTPLAY, planned, not built yet):
- A video or sound file whose edit list has more than one part will play all of its parts, in the order the list gives
  them. Today only its first part plays; the player reads the rest of the list but does not play it.
