# UnaOS building its own boot card: where it stands

The aim: a machine that runs UnaOS builds the next UnaOS boot
card by itself, with nothing borrowed from another system.

Done, tested on the build machine:

- **The source on the card is clean.** It leaves out the 150 MB
  of evidence logs and says so on the card.
- **The 17 programs on the card** are built by our own builder.
  The parts that were done by outside tools (stripping, symbol
  tables, the witness table) are ours now, byte for byte the same.
- **Two cards no longer get mixed up.** A card written to a stick
  can be given an identity of its own.
- **Files on the card carry the date of the source**, not 1980.
- **The outside crates travel with the source.** Everything the
  kernel, the loader and the programs need is one 6.6 MB file
  beside it. We built all of them from that file alone, with the
  network cut off.

Still to do here:

- The checks on the finished kernel, without outside tools.
- The steps that put the card together, as one program.
- The check of each program's first instructions.

Not tried yet, and it is the real test: building on UnaOS
itself, and writing to a real stick. The bench does both.
