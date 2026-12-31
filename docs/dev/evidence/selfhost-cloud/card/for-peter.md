# UnaOS building its own boot card: where it stands

The aim: a machine that runs UnaOS builds the next UnaOS boot
card by itself, with nothing borrowed from another system.

Every step on our side is written. Each was tested on the build
machine against the way it is done today:

- **The source on the card is clean.** It leaves out the 150 MB
  of evidence logs and says so on the card.
- **The outside crates travel with the source**, in one 6.6 MB
  file. We built the kernel, the loader and programs from that
  file alone, with the network cut off.
- **The 17 programs** are built by our own builder. What outside
  tools did to them is ours now, byte for byte the same.
- **The checks** on the finished kernel and on each program's
  first instructions run without outside tools. They catch a
  few faults the old ones let pass.
- **The card itself** is put together by one program where
  thirteen ran before. A card made both ways holds the same
  files, the same 5,140 job records and the same boot part.
- **It takes half the room.** The card is made in one file, not
  two. When it is done it is opened again and checked.
- **It will not wipe the wrong disk.** It writes to a disk only
  if you name it and nothing on it is in use. If the disk holds
  something that is not a UnaOS card, you must also say that it
  may be erased.
- **Two cards no longer get mixed up.** A card written to a stick
  can be given an identity of its own.
- **Files on the card carry the date of the source**, not 1980.

One thing a card built on UnaOS will lack: it cannot say what
the last flight still owed, because the flight papers are not on
the card. It says so while it builds.

Not tried yet, and it is the real test: building on UnaOS
itself, booting such a card, and writing to a real stick. The
bench does all three.
