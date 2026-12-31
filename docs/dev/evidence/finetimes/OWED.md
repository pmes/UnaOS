# Two things for others

## For the self-hosting builder: `linuxabi/meta.rs:106` (SR10915)
1. In `set_times`: `let now = fs.stamp_of(id).map_err(|_| VfsError::Backend("io"))?;` in place of `let now = fs.stamp();`. `UnaFS::stamp_of` is on exec-finetimes since 6efe1fb62.
2. Today, on a disk an older system wrote last, with no clock set (or its lock held at that moment), `touch notes.c` can date the file 2026-01-01, months before the date it had.
3. `make` then takes the file just touched for older than what was built from it, and does not build it again. `stamp()` does not know which file is meant; `stamp_of` starts from that file's own time.

## For the owner: when a time server says a date more than a day away from the machine's own clock
Read in the code, not run. Its answer is not signed: a wrong or a forged server looks like a right one.

**A. Believe it at once (today).** A file saved while the date is wrong keeps the wrong date, also after the clock is right.
- Wrong date ahead: afterwards new files get the right date again, so that file looks newer than every later edit until it is saved again. A build can miss an edit.
- Wrong date behind: the file looks older than what was built before it. A build can miss that very edit.

**B. Ask a person first.** The clock stays as it is, and the screen says: "A time server says 3 March 2031. This machine says 30 December 2026. Use the server's date?" A file saved meanwhile gets the machine's own date, in order.
- Without asking: a difference under a day; a machine with no clock at all; a clock that stands before the day the system was made (an empty battery).
- The cost: if the machine's own clock is the wrong one, files get wrong dates until someone answers; an unattended machine stays wrong.

**Recommended: B.** A wrong server then harms no file by itself, and the question comes only when one of the two clocks is more than a day off.
