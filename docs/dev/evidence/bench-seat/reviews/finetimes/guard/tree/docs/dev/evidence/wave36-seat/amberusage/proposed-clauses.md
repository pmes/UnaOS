# AMBERUSAGE — proposed clauses (CODEX is Peter's file: proposed, not edited)

## docs/CODEX.md §2, the Amber Bytes row, Technical Role (R139, R141)

Today: "**The Block.** Partitioning (GPT), Formatting, Block-level recovery."

Proposed: "**The Block.** Partitioning (GPT), Formatting, Block-level recovery; and where a volume's space went: its
usage drawn as a picture, the hidden parts (kept versions, snapshots, the file system's own share), the check before
a big job and the help to free space, outdated things first."

## docs/CODEX.md §2, the Matrix row

Unchanged text. The by-size view is a mode of Matrix's Finder (R140, R141 "yes matrix is the handler").

## handlers/amber_bytes/README.md (edited in SR1358, the handler's own file)

Today: "It is deliberately **not** a file manager and **not** a durable-memory service."

Edited to: "It is not a file manager (Matrix is) and not a durable-memory service: it answers where a volume's space
went and what freeing it would return, and the file browser shows that answer as its by-size view (R139, R140)."

## docs/dev/blueprint/handlers.md, the Amber Bytes row of §3 (in SR1358, in place: the sheet is at its line cap)

Appended: "; where a volume's space went: `usage_core` (AMBERUSAGE SR1357; `amber usage`, `amber fit`), the by-size
view of Matrix's Finder over the same core (SR1358)".

## docs/CODEX.md §2, the Matrix row, Technical Role (AMBERTHUMBS SR1485, R144; proposed, not edited)

Today the delegation is stated in the code (handlers/matrix/src/finder.rs `facet_delegation`): an image a person
OPENS goes to Facet. Unchanged.

Proposed, appended: "Matrix shows small pictures of the files it lists (a picture's, a film's first picture, a sound's
waveform), made in its own worker by the shared thumb_core within a size and time budget, for what is on the screen
only, kept in memory only; opening a file to view it stays Facet's and Stria's."
