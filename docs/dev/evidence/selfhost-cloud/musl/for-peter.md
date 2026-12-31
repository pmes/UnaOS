# UnaOS's own compiler, tried today

UnaOS ships the "musl" build of the Rust compiler. Until today we had only tested its sister build, because the real one was not
here. You let us download it. This is what it showed.

**It works.** With UnaOS's own rules in place, the real compiler built the whole UnaOS kernel from source, start to finish. We ran
it on a Linux machine that answers as UnaOS does. Nothing was started on your Mac yet. Our program loader, the piece that starts
such tools, needed no repair.

**It found a serious bug, before you could.** On UnaOS, after you changed a file, the compiler would not have noticed. It would have
said "done" and handed you the old program, every time. The bench cured this the same day, and it is checked with both compilers.

**What is left**
- Speed. This build of the compiler is about 1.7 times slower than its sister on any system. It also asks for memory in very many small pieces, and UnaOS keeps a long list of them. We found a small change that
  makes that list ten times shorter. The bench has it.
- Memory. Building the kernel needs about 3 GB for one program. Your 16 GB MacBook Pro has room.
- On USB sticks formatted for Windows (FAT), a change made within two seconds of a build is missed. That is the format's own limit,
  and UnaOS says so. Build on UnaOS's own disk format.

**Next:** the same build on UnaOS itself.
