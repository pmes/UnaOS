# KERNEL: quick hacks, stand-ins, toy limits and borrowed parts already in UnaOS

Tree: /home/pmes/src/github.com/pmes/exec/join-stage (branch exec-join-stage). By reading only: nothing was built, booted or run.
Paths are under unaos/crates/kernel/src unless they start with another top directory. `x/syscall.rs` = arch/x86_64/syscall.rs, `a/syscall.rs` = arch/aarch64/syscall.rs, `lnx/` = arch/x86_64/linuxabi/, `una-abi` = unaos/crates/una-abi/src/lib.rs.
Where no cure is named, none was seen in a light search of the queues; that is not a statement that none exists.

## Count: 231 findings

| class | count |
|---|---|
| STAND-IN | 98 |
| TOY LIMIT | 66 |
| DROPS DATA | 12 |
| SLOW BY DESIGN | 34 |
| SECURITY | 13 |
| ONE-ARCH | 6 |
| HANG | 2 |

## A. Native programs: files, pipes, memory, threads

1. **STAND-IN**: The native open/read/write file calls on x86 are test scaffolding: they serve three built-in names from memory (HELLO.BIN, SCRATCH.BIN, GROW.BIN). `x/syscall.rs:11594, 11612-11636`. Meets: opening any other ordinary file by name answers "no such file" in every shipped image (see the next line).
2. **STAND-IN**: Opening a real file on disk through that call needs the build knob UNAOS_IRQSTORAGE, and none of the four image lines sets it. `x/syscall.rs:13106-13122; unaos/scripts/image-line*.env`. Meets: programs must use the separate whole-path calls instead of a file handle.
3. **STAND-IN**: Creating a file through that call works only for twelve names fixed in a table (MIDDEN.BIN, OTHER.BIN, COPY.BIN and test names). `x/syscall.rs:12364`. Meets: creating any other name is refused.
4. **STAND-IN**: SYS_SPAWN without a path always starts the test program HELLO.BIN. `x/syscall.rs:15286-15350`. Meets: the plain "start a program" call cannot start your program; SYS_SPAWN_PATH is the real one.
5. **STAND-IN**: Every program exit runs through about 25 string compares against test-task names built into the production exit path. `x/syscall.rs:2662-2908`. Meets: test code ships in, and runs in, the live kernel.
6. **STAND-IN**: A native pipe is only "a launcher reads its child's console text"; there is no general pipe object to hand to any program. `pipe.rs:7-24`. Meets: no cmd1 to cmd2 plumbing between native programs as a kernel object.
7. **DROPS DATA**: When a native pipe's 64 KiB ring is full the extra output is thrown away and only counted; the writer is not made to wait. `pipe.rs:135-155`. Meets: a long build log or a big result arrives with pieces missing.
8. **DROPS DATA**: Native SYS_WRITE carries text only: it stops at the first byte that is not valid UTF-8. `x/syscall.rs:9645-9655`. Meets: a native program cannot pipe or print binary data.
9. **STAND-IN**: There is no native error stream: only descriptor 1 exists, so errors and output are one stream. `una-abi CONSOLE_FD; pipe.rs:23`. Meets: a build tool cannot tell errors from results.
10. **STAND-IN**: A child's standard input is keyboard key events pushed into a 32-entry ring, not a byte stream. `x/syscall.rs:31376-31409, 4905`. Meets: feeding a file into a native program is not possible at speed or in binary.
11. **TOY LIMIT**: Eight native pipes for the whole machine; the ninth launch is refused. `una-abi:2661`. Meets: a parallel build stops at eight captured children.
12. **SLOW BY DESIGN**: Reading an empty native pipe answers "try again" at once; there is no waiting read. `x/syscall.rs:31313`. Meets: the reader must poll, burning time or adding delay.
13. **SLOW BY DESIGN**: Pipe bytes are copied one at a time under one lock shared by all pipes. `pipe.rs:135-190`. Meets: all pipes slow each other.
14. **TOY LIMIT**: Four open files per native program, x86. `x/syscall.rs:11657`. Meets: the fifth open fails.
15. **TOY LIMIT**: Four open files per native program, aarch64. `a/syscall.rs:4725`. Meets: the fifth open fails.
16. **TOY LIMIT**: Eight handles per native program, x86. `x/syscall.rs:14826`. Meets: files, sockets and grants together run out at eight.
17. **TOY LIMIT**: Eight handles per native program, aarch64. `a/syscall.rs:4204`. Meets: as above.
18. **TOY LIMIT**: Three writable-file buffers for the whole machine, one 4 KiB page each. `x/syscall.rs:12578`. Meets: a fourth writable open anywhere is refused.
19. **TOY LIMIT**: Largest file reachable through a native handle on disk is 64 KiB (when the knob is on). `x/syscall.rs:11563, 9990`. Meets: a larger write answers "no space" on a disk with space.
20. **TOY LIMIT**: A growing write through a handle takes at most 512 bytes a call on x86. `x/syscall.rs:11547`. Meets: very many calls for one file.
21. **TOY LIMIT**: Names given to the native open call are at most 40 characters. `x/syscall.rs:11604; a/syscall.rs:9119`. Meets: ordinary long paths are refused.
22. **TOY LIMIT**: Four file grants per program. `x/syscall.rs:12026; a/syscall.rs:5483`. Meets: sharing a fifth file is refused.
23. **TOY LIMIT**: Eight handle transfers in flight for the whole machine. `x/syscall.rs:13850; a/syscall.rs:9818`. Meets: one busy program can use up everyone's.
24. **TOY LIMIT**: Sixteen derived capabilities for the whole machine. `x/syscall.rs:14306; a/syscall.rs:10225`. Meets: the next answers "try again".
25. **TOY LIMIT**: Twenty-four native threads (joinable) for the whole x86 machine. `x/syscall.rs:8980`. Meets: a parallel compiler and one other program run out.
26. **TOY LIMIT**: Eight native threads for the whole aarch64 machine. `a/syscall.rs:11160`. Meets: as above, sooner.
27. **TOY LIMIT**: A new native thread can only be asked onto "this core" or "one sibling core". `x/syscall.rs:9028`. Meets: a program cannot spread itself; later stealing is the only spread.
28. **TOY LIMIT**: A native program and all its memory must fit one 64 MiB window. `una-abi:1205`. Meets: a compiler, linker or browser-size job cannot run natively.
29. **TOY LIMIT**: Native stack is 64 KiB by default and 1 MiB at most. `una-abi:1207, 1209`. Meets: deep recursion crashes; compilers need 8 MiB.
30. **TOY LIMIT**: A native program may have at most eight load segments. `x elf.rs:64; a/syscall.rs:8673`. Meets: some ordinary linked programs are refused.
31. **TOY LIMIT**: A native program gets at most 32 arguments in 4 KiB. `una-abi:1340-1342`. Meets: a linker command line does not fit.
32. **TOY LIMIT**: Starting a program by path takes at most 255 bytes of argument. `una-abi:2497`. Meets: no real compiler command line can be passed.
33. **STAND-IN**: Native programs get no environment variables. `una-abi ARGS block, 1336-1346`. Meets: tools cannot be configured the normal way.
34. **STAND-IN**: Native programs have no memory-mapping call at all, only grow-the-heap. `una-abi (no such SYS_ constant)`. Meets: no mapped files, no shared memory, no memory outside the window; the Linux layer has these, native does not.
35. **STAND-IN**: Native programs have no poll or wait-for-any call. `una-abi (no such SYS_ constant)`. Meets: a server must loop over each socket.
36. **STAND-IN**: Native programs have no signals; SYS_KILL reaches only your own piped child. `una-abi:2665`. Meets: no clean interrupt, no handler.
37. **STAND-IN**: Native futex has no timeout. `una-abi:352-354`. Meets: a timed wait must be faked by polling.
38. **TOY LIMIT**: Sixty-four futex addresses may be waited on in the whole machine. `x sched.rs:4038; a sched.rs:6957`. Meets: past that a lock answers "try again" and programs spin.
39. **HANG**: A 33rd waiter on one futex, semaphore or condition stops the whole kernel by assertion; today's 24-thread cap hides the futex case. `x sched.rs:209, 3913, 4225; a sched.rs:292, 6849, 7193, 7666`. Meets: raising the thread limit turns this into a machine stop.
40. **SLOW BY DESIGN**: Every futex wake walks all 64 buckets taking each lock, with interrupts off. `x sched.rs:4283-4329`. Meets: locks get slower for everyone as cores are added.
41. **TOY LIMIT**: Reads and writes by path carry at most 32 KiB a call, and paths at most 255 bytes. `una-abi:1305-1307`. Meets: large files take thousands of calls.
42. **SLOW BY DESIGN**: Each path read finds the file again from the root (two mount tables, three FAT mounts, three walks, 6 to 21 ms per 32 KiB by the queue's measurement). `docs/dev/QUEUE.md:735`. Meets: film and file reading is slowed several times over. Cure: open row PATHREADCOST.
43. **TOY LIMIT**: Clipboard holds 4 KiB of text only. `una-abi:1697`. Meets: copying more, or a picture, is refused.
44. **TOY LIMIT**: Messages between programs carry at most 4 KiB. `una-abi:635`. Meets: larger data must be chopped.
45. **TOY LIMIT**: Names on the program message bus are 12 characters (the old 8.3 shape). `una-abi:662`. Meets: longer names are refused.
46. **TOY LIMIT**: A message inbox holds 16 messages. `x/syscall.rs:24748`. Meets: a burst is refused.
47. **DROPS DATA**: "Open with" keeps four waiting files; the fifth drops the oldest. `x/syscall.rs:32085-32114`. Meets: open five files at once and one never opens.
48. **TOY LIMIT**: Random bytes come at most 256 per call. `una-abi:1164`. Meets: callers must loop.
49. **SLOW BY DESIGN**: Starting a program reads the whole file into kernel memory, resolves the path three times, then copies it. `x/syscall.rs:30980-30983`. Meets: slow start and double memory for big programs.
50. **SLOW BY DESIGN**: Native sockets answer "try again" for accept, connect and receive; nothing sleeps until data comes. `x/syscall.rs:9394, 9439, 9576`. Meets: network programs poll.
51. **SLOW BY DESIGN**: Kernel calls start with interrupts turned off and leave them off unless a call turns them on. `x/syscall.rs:286-288`. Meets: a long call delays the mouse, sound and timers on that core.
52. **TOY LIMIT**: A program's menu is limited to four titles, two levels, 24-character labels, 64 items. `una-abi:769-773`. Meets: large applications cannot show their menus.
53. **TOY LIMIT**: Program address-space numbers stop at 127. `procslot.rs:28`. Meets: the 128th program cannot start however much memory there is.

## B. Linux layer

54. **STAND-IN**: UnaOS builds itself only with Linux compiler programs run through the Linux layer (self-build steps 1 to 6). `lnx/selfbuild.rs to selfbuild6.rs`. Meets: there is no native compiler, so the system depends on another system's tools. Cure: a separate native compiler plan is running outside this audit.
55. **STAND-IN**: The native "selfhost" module only reads the source tree; it compiles nothing. `selfhost/mod.rs`. Meets: the name promises more than exists.
56. **STAND-IN**: The window self-test starts Linux programs to do its check. `window2.rs:92-222`. Meets: without the Linux layer part of a core check is skipped.
57. **STAND-IN**: The core x86 scheduler recognises Linux tasks by comparing the task name "linuxabi". `x sched.rs:2562, 6417, 8220-8265`. Meets: the borrowed layer is wired into the heart of the system by a string.
58. **STAND-IN**: The native x86 call path asks "is this a Linux task?" first on every call. `x/syscall.rs:2555`. Meets: every native call pays for the Linux layer.
59. **STAND-IN**: The Linux layer keeps its own file table; native has only the four-slot one above. `lnx/fd.rs; lnx/sys.rs:46`. Meets: no real native equal.
60. **STAND-IN**: The Linux layer keeps its own pipes, which wait properly; the native ones drop data. `lnx/fd.rs:13-18`. Meets: no real native equal.
61. **STAND-IN**: The Linux layer keeps its own futex list. `lnx/thread.rs:540`. Meets: two lock systems, neither whole.
62. **STAND-IN**: The Linux layer keeps its own memory mapping, lazy pages and copy-on-write. `lnx/vm.rs; lnx/cow.rs`. Meets: no native equal.
63. **STAND-IN**: The Linux layer keeps its own signals. `lnx/signal.rs`. Meets: no native equal.
64. **STAND-IN**: The Linux layer keeps its own fork and process table. `lnx/proc.rs`. Meets: no native equal of fork; native has spawn.
65. **ONE-ARCH**: Linux programs do not run at all on the Pi or the Orin. `lnx/ exists only under arch/x86_64`. Meets: "runs Linux programs" is true on Intel/AMD only.
66. **TOY LIMIT**: One Linux program session for the whole machine. `lnx/mod.rs:740`. Meets: a second is refused with "another Linux program is running".
67. **SLOW BY DESIGN**: All threads and children of a Linux program run on one core. `lnx/mod.rs:925; lnx/proc.rs:394; lnx/thread.rs:303`. Meets: an eight-core machine compiles on one core.
68. **STAND-IN**: Asking for another core is answered "done" and ignored. `lnx/sys2.rs:101`. Meets: a program believes it was spread out.
69. **TOY LIMIT**: A Linux program is stopped after ten minutes. `lnx/mod.rs:1053`. Meets: a long compile is killed.
70. **TOY LIMIT**: Sixteen Linux processes. `lnx/proc.rs:16`. Meets: a parallel build fails to start more.
71. **TOY LIMIT**: Twelve Linux threads per session. `lnx/thread.rs:32`. Meets: the compiler or linker fails to start a thread.
72. **TOY LIMIT**: Thirty-two floating-point save slots for Linux tasks. `lnx/fpu.rs:36`. Meets: a hidden ceiling on tasks.
73. **DROPS DATA**: Recording a thread's key may fail and the failure is ignored. `lnx/thread.rs:308`. Meets: a thread may lose its identity silently.
74. **STAND-IN**: No AVX: only the old 512-byte processor state is saved. `lnx/mod.rs header; lnx/fpu.rs`. Meets: programs built for modern processors do not run, or run slowly.
75. **TOY LIMIT**: 256 open files for a Linux program. `lnx/sys.rs:46`. Meets: a big link can run out.
76. **TOY LIMIT**: Polling more than 256 files at once is refused. `lnx/sys.rs:767`. Meets: servers fail.
77. **TOY LIMIT**: Program arguments and environment stop at 256 words or 256 KiB. `lnx/proc.rs:451, 455`. Meets: link lines with many objects fail.
78. **SLOW BY DESIGN**: Every waiting Linux call (read, poll, futex, wait, sleep) loops and yields instead of sleeping. `lnx/mod.rs:605-646`. Meets: a waiting program uses a core.
79. **SLOW BY DESIGN**: The kernel task running the session also loops and yields. `lnx/mod.rs:933-948`. Meets: more wasted core time.
80. **SLOW BY DESIGN**: Every blocking call and the first 48 calls are printed to the serial line. `lnx/mod.rs:635-653`. Meets: programs run at serial-cable speed at those points.
81. **SLOW BY DESIGN**: File writes go to disk in 4 KiB pieces, each its own transaction. `lnx/sys.rs write_desc; lnx/sys3.rs:259`. Meets: compiler output is written very slowly.
82. **SLOW BY DESIGN**: Each mapped-file page is fetched singly with a lookup and a read. `lnx/vm.rs:390-415`. Meets: loading a big compiler is slow.
83. **SLOW BY DESIGN**: Page faults search plain lists of tables and mappings from the start. `lnx/mod.rs leaf_slot; lnx/vm.rs gap/overlaps`. Meets: slower as a program grows.
84. **HANG**: A futex shared between two Linux processes never wakes the other one. `lnx/thread.rs:646-647`. Meets: the waiting process sleeps for ever.
85. **STAND-IN**: Shared memory after fork is a private copy. `lnx/vm.rs:26-28`. Meets: two processes that share memory do not see each other's writes.
86. **STAND-IN**: vfork is treated as an ordinary fork; the parent is not held. `lnx/sys.rs:1050`. Meets: programs that rely on the wait misbehave.
87. **STAND-IN**: Other futex operations (priority locks and the like) are absent. `lnx/thread.rs:675`. Meets: programs that need them fail.
88. **STAND-IN**: The Linux clock says 1970: time of day is seconds since boot. `lnx/sys.rs:942-948, 1106-1112; lnx/sys2.rs:130-135`. Meets: make and certificates see wrong dates, while file dates are real.
89. **SECURITY**: "Secure random" for Linux programs is a simple counter-seeded generator (millisecond clock and process number). `lnx/sys.rs:1153-1165`. Meets: keys made by a Linux program can be guessed; the kernel's real generator is not used.
90. **SECURITY**: The random stack-guard seed for Linux programs comes from the cycle counter. `lnx/elf.rs:235`. Meets: stack protection is guessable.
91. **SECURITY**: Linux programs load at fixed addresses. `lnx/ldso.rs:14; lnx/elf.rs:28`. Meets: attacks know where everything is.
92. **SECURITY**: Every Linux program is told it is root, and asking to become another user says "done". `lnx/sys.rs:1166`. Meets: programs that drop their rights believe they did.
93. **STAND-IN**: chmod and chown say "done" and do nothing. `lnx/sys2.rs:104-116`. Meets: a private file stays as it was.
94. **STAND-IN**: File owner, mode and link count are invented (root, 0755/0644, 1). `lnx/sys.rs put_stat; lnx/sys3.rs:196-207`. Meets: tools read false facts.
95. **STAND-IN**: An open file's dates are reported as zero. `lnx/sys.rs put_stat; lnx/sys3.rs:181`. Meets: make-style tools may rebuild or skip wrongly.
96. **STAND-IN**: Setting resource limits says "done" and does nothing. `lnx/sys2.rs:103; lnx/sys.rs:1116`. Meets: limits are not kept.
97. **STAND-IN**: Processor time used is always zero. `lnx/sys2.rs:122-129`. Meets: timing tools show nothing.
98. **STAND-IN**: sched_yield says "done" without yielding. `lnx/sys.rs:1023`. Meets: spin loops hold the one core.
99. **STAND-IN**: Thread names are accepted and forgotten. `lnx/sys2.rs:117-121`. Meets: debugging shows one name.
100. **STAND-IN**: Reserving disk space says "done" without reserving (keep-size form). `lnx/sys3.rs:331`. Meets: a later write can still find the disk full.
101. **STAND-IN**: Edge-triggered epoll is served as level-triggered. `lnx/sys3.rs:11`. Meets: servers may spin.
102. **STAND-IN**: The signal mask of ppoll and epoll_pwait is ignored. `lnx/sys.rs:977-988; lnx/sys3.rs:604`. Meets: rare lost or early signals.
103. **STAND-IN**: Datagram and packet socket pairs are served as a byte stream. `lnx/sys3.rs:520-522`. Meets: message edges are lost.
104. **STAND-IN**: Linux programs have no network sockets. `lnx/sys2.rs:148-151; lnx/sys3.rs:517`. Meets: curl, git and package tools cannot reach the net.
105. **STAND-IN**: No symbolic links; readlink always fails. `lnx/sys2.rs:153-162; fs/vfs.rs:96`. Meets: source trees with links do not work.
106. **STAND-IN**: Stop and continue signals are ignored. `lnx/proc.rs:626-628`. Meets: job control does not work.
107. **DROPS DATA**: Linux standard output and error are one stream. `lnx/mod.rs:868-872`. Meets: errors cannot be told from results.
108. **DROPS DATA**: Console output past 256 KiB is cut to the last 128 KiB. `lnx/fd.rs:121-130`. Meets: the first errors of a long build vanish.
109. **DROPS DATA**: Console output is forced into text; other bytes are replaced. `lnx/mod.rs:752`. Meets: binary output is damaged.
110. **DROPS DATA**: Typed or fed input past 64 KiB is dropped silently. `lnx/fd.rs:86-95`. Meets: piped input loses its end.
111. **DROPS DATA**: Only plain ASCII keys, up to 1024 in a line, reach a Linux program. `lnx/mod.rs:796-799`. Meets: accented letters cannot be typed.
112. **STAND-IN**: Terminal size is fixed at 80x25 and terminal settings are refused or zero. `lnx/sys.rs:998-1018`. Meets: full-screen programs draw wrongly.
113. **TOY LIMIT**: A Linux file cannot be sized above 128 MiB. `lnx/sys3.rs:39, 218`. Meets: large build outputs fail.
114. **SLOW BY DESIGN**: Cutting a file shorter reads the whole kept part into kernel memory and writes it back. `lnx/sys3.rs:271-291`. Meets: slow, and fails on large files.
115. **SLOW BY DESIGN**: Listing a folder looks each name up on disk again. `lnx/sys.rs getdents`. Meets: large folders list slowly.
116. **STAND-IN**: No /proc except one special-cased name. `lnx/sys2.rs:23-28`. Meets: many tools fail.
117. **STAND-IN**: busybox is recognised by its file name and treated specially. `lnx/mod.rs:1036-1048`. Meets: a rule for one program.
118. **STAND-IN**: The kernel links Linux programs itself instead of running their own loader. `lnx/ldso.rs`. Meets: programs depending on the real loader differ.
119. **TOY LIMIT**: A fixed-address Linux program must fit in the 64 MiB window. `lnx/elf.rs:24`. Meets: large static compilers of that kind are refused.
120. **DROPS DATA**: If a stopped Linux task does not end in half a second its memory is given up as lost. `lnx/mod.rs:963-1011`. Meets: memory is gone until reboot.
121. **SLOW BY DESIGN**: Ending a Linux program always waits 50 ticks. `lnx/mod.rs:953`. Meets: each of thousands of compiler runs pays it.

## C. Memory, cores, scheduling

122. **TOY LIMIT**: x86 uses at most eight cores; others are left off. `x gdt.rs:75; x smp.rs:802`. Meets: a 12- or 16-thread machine loses the rest.
123. **TOY LIMIT**: The x86 kernel heap is a fixed 256 MiB. `allocator.rs:40`. Meets: large windows and files fail with gigabytes free.
124. **TOY LIMIT**: The aarch64 kernel heap is a fixed 48 MiB. `allocator.rs:42`. Meets: the same, much sooner.
125. **SLOW BY DESIGN**: The kernel heap is one linked list searched from the start, under one lock, with interrupts off. `allocator.rs:57-81`. Meets: all cores wait for each other, longer as memory breaks up.
126. **SLOW BY DESIGN**: Sleeping tasks are kept in an unsorted list scanned for each wake. `x sched.rs:6843-6849`. Meets: many sleeping programs cost more per tick.
127. **STAND-IN**: No swap and no lazy memory for native programs was found. `x memory.rs:4410 (sys_sbrk)`. Meets: memory asked for is memory used.
128. **STAND-IN**: x86 kernel tables and the Linux and native layers still share a pool found by the Linux layer's code. `frames.rs:542`. Meets: core memory set-up came from the borrowed layer.
129. **TOY LIMIT**: Kernel task stacks are 16 to 64 KiB. `x sched.rs:95-174; a sched.rs:42`. Meets: deep kernel work must be split or it overruns.

## D. Files and disks

130. **SLOW BY DESIGN**: Each FAT read walks the file's chain again from its first cluster. `fs/fat.rs:2924-3052`. Meets: reading a big file in pieces gets slower with every piece.
131. **TOY LIMIT**: One 65,536-cluster cap in the FAT path resolver. `fs/fat.rs:7736`. Meets: very large files or folders are refused there.
132. **STAND-IN**: FAT12 disks are refused. `fs/fat.rs:1495`. Meets: small old media do not open.
133. **STAND-IN**: exFAT is read-only. `fs/exfat.rs:19-31; unaos/libs/fs/exfat_core/src/lib.rs:22`. Meets: large SD cards and sticks can be read but not written.
134. **STAND-IN**: No symbolic links in the file system layer. `fs/vfs.rs:96`. Meets: links from other systems cannot be kept.
135. **SLOW BY DESIGN**: One lock covers the whole mounted UnaFS volume. `fs/unafs.rs:623`. Meets: one program's disk work holds up the others.
136. **SLOW BY DESIGN**: The NVMe driver has one command outstanding at a time. `drivers/nvme.rs:46`. Meets: a fast SSD runs at a fraction of its speed.
137. **SLOW BY DESIGN**: Most NVMe waits are a spin; only one kind of caller sleeps. `drivers/nvme.rs:16-23`. Meets: disk work burns a core.
138. **SLOW BY DESIGN**: The SATA driver uses no interrupts and one command slot. `drivers/ahci.rs:32, 692`. Meets: as above, on the MacBook's SSD.
139. **TOY LIMIT**: Only the first namespace of an NVMe disk is seen. `drivers/nvme.rs:31`. Meets: other namespaces are invisible.
140. **STAND-IN**: No TRIM for SSDs. `drivers/nvme.rs:31`. Meets: an SSD slows down with age.
141. **SLOW BY DESIGN**: The x86 SD card runs one data line at 25 MHz. `drivers/sdhc.rs:78`. Meets: about 3 MB/s at best from the boot card.
142. **SLOW BY DESIGN**: The Orin SD card runs one data line at 25 MHz. `a sdmmc_tegra.rs:54-56, 985`. Meets: as above.
143. **SLOW BY DESIGN**: The Orin SD driver copies through the processor and polls. `a sdmmc_tegra.rs:377-383`. Meets: the core is busy for the whole transfer.
144. **SLOW BY DESIGN**: The Pi SD driver copies through the processor and polls. `drivers/emmc2.rs:5-6, 50`. Meets: as above.
145. **TOY LIMIT**: Four USB disks. `drivers/block.rs:191`. Meets: a fifth is not seen.
146. **TOY LIMIT**: Four SATA disks. `drivers/ahci.rs:183`. Meets: a fifth is not seen.
147. **TOY LIMIT**: Installer snapshot: 128 MiB a file, 160 MiB in all. `install/selfinstall.rs:28`. Meets: a larger system cannot install itself.
148. **TOY LIMIT**: Clone installer: 32 and 40 MiB. `install/clone.rs:74-77`. Meets: as above.
149. **TOY LIMIT**: Whole-file FAT replace stops at 32 KiB on its path. `fs/vfs.rs:5484`. Meets: larger files take another, weaker road.
150. **SLOW BY DESIGN**: Camera and phone transfer loads whole files, up to 128 MiB, into kernel memory. `drivers/xhci/ptp.rs:672`. Meets: long films cannot be copied that way.
151. **TOY LIMIT**: File search goes ten folders deep. `fs/search.rs MAX_DEPTH`. Meets: deeper files are not found.
152. **TOY LIMIT**: The file manager lists 2,048 entries. `video/quarry/live.rs:184`. Meets: files past that do not appear.
153. **TOY LIMIT**: The file manager keeps 160-character paths. `video/quarry/live.rs:184-195`. Meets: deep folders cannot be opened.
154. **TOY LIMIT**: The built-in text editor and viewer stop at 256 KiB. `video/textedit.rs; video/fileview.rs`. Meets: larger text cannot be edited.

## E. Security

155. **SECURITY**: The disk "protected" by the login password is not enciphered: the kernel seals the key slot with cipher 0 and the data stays readable. `keyring.rs:1081; fs/users.rs:4257; unaos/libs/fs/unafs/src/keyslot.rs:47-50`. Meets: take the card out and read every file; erase the slot and it mounts with no password. The real cipher exists, but only tests.rs:1148 in the kernel asks for it.
156. **SECURITY**: The kernel's own program code stays writable unless UNAOS_WXNRO is set, and no image line sets it. `unaos/arroyo:326-333; unaos/scripts/image-line*.env`. Meets: a kernel bug can rewrite the kernel.
157. **SECURITY**: x86 has no guard against the kernel touching program memory by mistake (SMAP): only SMEP is set. `x/syscall.rs:283`. Meets: one bad pointer check is enough.
158. **SECURITY**: The Orin has that guard (PAN) in hardware and runs with it off. `a mmu_tegra_el0.rs:74-94`. Meets: as above.
159. **SECURITY**: No address randomisation for the kernel or native programs. `una-abi:1196, 1354 (fixed bases)`. Meets: attacks know every address.
160. **SECURITY**: A program is trusted because of where it lies (the system volume); there is no signature check. `fs/apptrust.rs:9-15`. Meets: anything that gets into /apps is trusted.
161. **SECURITY**: Boards with no hardware random source (Pi 4, Orin) use timing jitter of unmeasured quality. `rand.rs:24-31, 119-137`. Meets: keys and salts rest on an unknown amount of chance.
162. **SECURITY**: Passwords use PBKDF2 with a floor of 10,000 rounds, while the disk key uses the stronger Argon2. `fs/users.rs:126-138`. Meets: a stolen user table is cheaper to guess.
163. **SECURITY**: The desktop, file manager, settings, image viewer, shell and tests run inside the kernel. `docs/dev/QUEUE.md:594 (286 of 443 files counted as app debt)`. Meets: a fault in a picture viewer can take down or take over the machine. Cure: open: KERNELWALL and its KWOUT jobs.
164. **TOY LIMIT**: Eight users, eight-character names. `fs/users.rs:144-145`. Meets: a ninth person cannot be added.
165. **TOY LIMIT**: The login screen shows four users. `video/login.rs:278`. Meets: others are not shown.
166. **TOY LIMIT**: Eight records of 64 bytes in the pairing store. `fs/holocron.rs:140-144`. Meets: a ninth is refused.

## F. Network

167. **STAND-IN**: No IPv6: the network library is built with IPv4 only. `unaos/crates/kernel/Cargo.toml:4056, 4065`. Meets: IPv6-only networks do not work.
168. **TOY LIMIT**: Twenty-four sockets for all programs together. `smolnet.rs:371-376; net_phy.rs:971-974`. Meets: one browser can use them all.
169. **SLOW BY DESIGN**: TCP buffers are 2 KiB. `smolnet.rs:399; net_phy.rs:988`. Meets: downloads are slow, very slow over distance.
170. **TOY LIMIT**: UDP messages stop at 1,024 bytes. `smolnet.rs:393; net_phy.rs:985`. Meets: larger answers do not fit.
171. **TOY LIMIT**: Two name lookups at a time. `smolnet.rs:377; net_phy.rs:976`. Meets: web pages wait on names.
172. **TOY LIMIT**: The built-in fetch stops at 4 MiB. `net_fetch.rs:10`. Meets: larger downloads fail.
173. **STAND-IN**: With no address from the router the Orin takes a made-up 192.168.1.2. `a rtl8168_tegra.rs:5527`. Meets: it can clash with another machine.
174. **STAND-IN**: A USB network adapter on the old USB 2 controller is claimed and announced "armed", but carries no data. `drivers/ehci/mod.rs:18964-18987 (datapath=stub)`. Meets: the adapter looks alive and nothing works.
175. **STAND-IN**: A small file server for the bench is built into the Pi's network driver. `a genet.rs:1670-1705`. Meets: test plumbing in a driver, on when its knob is set.
176. **SLOW BY DESIGN**: The Pi network driver is polled with its interrupts off. `a genet.rs:63-64, 846`. Meets: network speed depends on how often it is asked.
177. **ONE-ARCH**: Native programs on the aarch64 desktop image lines get no sockets unless a net6 knob is set, and neither line names one. `unaos/arroyo:2520-2676; image-line-pi.env; image-line-orin.env`. Meets: a native network program works on x86 and not there.

## G. Hardware, power, sound, screen

178. **ONE-ARCH**: No sound at all on the Pi and the Orin. `a/syscall.rs:27535-27575`. Meets: every program that plays sound is refused.
179. **ONE-ARCH**: No clipboard call for programs on aarch64. `a/syscall.rs (no SYS_CLIP_GET/SET arm)`. Meets: copy and paste fails in native programs there.
180. **ONE-ARCH**: No processor-load call on aarch64. `a/syscall.rs (no SYS_CPUPULSE arm)`. Meets: the load view has no data there.
181. **ONE-ARCH**: Moving a window, own process number and direct screen calls exist on aarch64 only. `x/syscall.rs (no SYS_WIN_MOVE, SYS_GETPID, SYS_FB_MAP arm)`. Meets: the same program gets "no such call" on x86.
182. **STAND-IN**: There is no sleep: closing the lid cannot suspend the machine to memory. `power.rs:536-541`. Meets: battery drains while closed.
183. **STAND-IN**: The Orin's graphics chip draws nothing: the code only studies how to start it. `a ga10b_probe.rs; a ga10b_ignite.rs`. Meets: all drawing is done by the processor.
184. **STAND-IN**: x86 sound plays only through the codecs written for by name (Apple's Cirrus; the ALC294 opens but plays nothing). `unaos/scripts/image-line-zenbook.env (HDATONE line)`. Meets: no sound on the Zenbook.
185. **STAND-IN**: Disks, sound, screen, WiFi and login are off in a plain build; each needs its own knob. `unaos/builder/src/main.rs:640-941; kernel Cargo.toml default = []`. Meets: build without the right list and the system lacks them silently.
186. **SLOW BY DESIGN**: USB is served by a loop that keeps asking, not by interrupts. `drivers/xhci/mod.rs:2152, 2249`. Meets: a constant cost and added delay.
187. **SLOW BY DESIGN**: USB 2 input is asked for by the same loop. `drivers/ehci/mod.rs:20-24, 379`. Meets: a busy screen can delay keys.
188. **SLOW BY DESIGN**: The Zenbook touchpad is read by a timed poll. `drivers/dwi2c.rs:777-778`. Meets: wasted wake-ups. Cure: partly done (interrupt hint, Z42).
189. **STAND-IN**: If no device tree answer is found, aarch64 PCI uses two QEMU addresses written into the code. `a pci.rs:7-8, 74-84`. Meets: another board gets nothing.
190. **STAND-IN**: Interrupt controller, serial and SD addresses are written in per board, not found. `a gic.rs:37-57; a serial.rs:13-53; drivers/emmc2.rs:29-30`. Meets: a new board needs a new build.
191. **STAND-IN**: A device that needs memory below 4 GiB gets a refusal when none is there; the copy path is not written. `dma.rs:42-44 (DMA-BOUNCE)`. Meets: the device fails on a full machine.
192. **DROPS DATA**: The input queue holds 64 events and drops what does not fit. `pal.rs:794, 813, 952-986`. Meets: a stall can lose key presses.
193. **TOY LIMIT**: Four I/O interrupt controllers, sixteen overrides. `x ioapic.rs MAX_IOAPICS`. Meets: larger PCs are not handled.
194. **TOY LIMIT**: Eight Bluetooth pairings, three connected. `drivers/ehci/bthid.rs:131-134`. Meets: a ninth is refused.
195. **TOY LIMIT**: Eight sounds mixed at once. `audio/mixer.rs:52`. Meets: a ninth is refused.
196. **TOY LIMIT**: WiFi keeps eight networks. `wifi/data.rs:856`. Meets: in a block of flats yours may be missing.
197. **TOY LIMIT**: Window titles hold 16 characters. `video/wm.rs:89`. Meets: long titles are cut.
198. **DROPS DATA**: Program lines on the serial log are cut at 1,536 bytes. `serial_line.rs:33, 203`. Meets: long error lines lose their end.

## H. Tests that can print PASS with a part not run

Taken from the queue's own open row PARTSKIPPED (docs/dev/QUEUE.md:853), which says the judge now marks these "not whole" while the lines still print PASS. I did not open each test.
199. **STAND-IN**: LOCKREG: three legs. `sync.rs:893`. Meets: a pass without the mount, card and binding checks. Cure: open row.
200. **STAND-IN**: U9x: memory only without a FAT volume. `x/syscall.rs:22035`. Meets: a disk write pass with no disk. Cure: open row.
201. **STAND-IN**: U10: the same. `x/syscall.rs:22189`. Meets: as above. Cure: open row.
202. **STAND-IN**: U10c: the same. `x/syscall.rs:22389`. Meets: as above. Cure: open row.
203. **STAND-IN**: U10d: the same. `x/syscall.rs:22557`. Meets: as above. Cure: open row.
204. **STAND-IN**: U11m2: the same. `x/syscall.rs:23683`. Meets: as above. Cure: open row.
205. **STAND-IN**: USERMGMT: deleting the last user. `fs/users.rs:3051`. Meets: that case unchecked. Cure: open row.
206. **STAND-IN**: HOMEPRIV: no second user. `fs/users.rs:3956`. Meets: privacy between users unchecked. Cure: open row.
207. **STAND-IN**: BOOTFATSEAM: two legs. `fs/bootfat.rs:347`. Meets: long names unchecked. Cure: open row.
208. **STAND-IN**: MOUNTCACHE: three legs. `fs/mountcache.rs:812`. Meets: disk swap unchecked. Cure: open row.
209. **STAND-IN**: STRIAAPP: sound. `striaapp.rs:161`. Meets: a player passes silent. Cure: open row.
210. **STAND-IN**: STRIA: sound. `unaos/crates/user-stria/src/ahead.rs:127`. Meets: as above. Cure: open row.
211. **STAND-IN**: UVCCAM: no camera. `drivers/xhci/uvc.rs:1088`. Meets: a camera pass with no camera. Cure: open row.
212. **STAND-IN**: CONSOLEPICK: no cable. `drivers/xhci/ftdi.rs:1090`. Meets: unchecked. Cure: open row.
213. **STAND-IN**: SLEEP: no battery. `power.rs:510`. Meets: unchecked. Cure: open row.
214. **STAND-IN**: GEN7ORDER: no R8. `drivers/gpu/gen7.rs:7749`. Meets: unchecked. Cure: open row.
215. **STAND-IN**: wifiscan: no radio. `wifi/verb.rs:241`. Meets: a WiFi pass with no WiFi. Cure: open row.
216. **STAND-IN**: wifijoin: no radio. `wifi/verb.rs:490`. Meets: as above. Cure: open row.
217. **STAND-IN**: WIFILEAVE: no radio. `wifi/verb.rs:628`. Meets: as above. Cure: open row.
218. **STAND-IN**: WPA2KAT: the zero-key leg. `wifi/verb.rs:512`. Meets: a security case unchecked. Cure: open row.
219. **STAND-IN**: LINUXABI3: busybox absent. `lnx/mod.rs:1198`. Meets: unchecked. Cure: open row.
220. **STAND-IN**: TEXTSCALE: installer screen. `tests.rs:7230`. Meets: unchecked. Cure: open row.
221. **STAND-IN**: OVERLAYS: app switcher. `tests.rs:7044`. Meets: unchecked. Cure: open row.
222. **STAND-IN**: SINKALL: USB volume. `tests.rs:5458`. Meets: unchecked. Cure: open row.
223. **STAND-IN**: PREEMPTAUDIT: two legs. `x sched.rs:9740`. Meets: unchecked. Cure: open row.
224. **STAND-IN**: DISKSLOW. `drivers/diskslow.rs:190`. Meets: part unchecked. Cure: open row.
225. **STAND-IN**: DISKSICK. `drivers/diskslow.rs:390`. Meets: part unchecked. Cure: open row.
226. **STAND-IN**: DISKRUN. `drivers/diskslow.rs:656`. Meets: part unchecked. Cure: open row.
227. **STAND-IN**: DONGLEBOOT: settings check. `video/desktopbuild.rs:435`. Meets: unchecked. Cure: open row.
228. **STAND-IN**: SETTINGSMAP: one leg. `video/settings.rs:4204`. Meets: unchecked. Cure: open row.
229. **STAND-IN**: ONEINSTANCE: file manager. `tests.rs:4274`. Meets: unchecked. Cure: open row.
230. **STAND-IN**: SCROLLVIEW: file manager. `tests.rs:5291`. Meets: unchecked. Cure: open row.
231. **STAND-IN**: PREFS-UNSET-RELAY: reset. `bus_route.rs:1440`. Meets: unchecked. Cure: open row.

## UNSURE (not counted)

- The boot recorder picks its disk from the default slot, which can change on hot-plug (flight_recorder.rs:176-200). The file describes a later identity check that refuses a wrong disk, and names a leftover case of two identical cards.
- `uname` answers "Linux 6.1.0-unaos" (lnx/sys.rs:1066): a false name, but Linux programs expect one.
- Drivers looping while the USB event ring has entries (drivers/xhci/mod.rs:6915 and others): no count in the loop itself; I did not trace whether a faulty controller can keep it fed for ever.
- drivers/xhci/ftdi.rs:28-33 still calls serial receive a stub, but line 527 onward builds it: a stale comment, not a missing part.
- WiFi: the MacBook image line's own notes call the Broadcom work up to its first transmit "tests"; I did not establish whether it can join a network.
- drivers/sdhc.rs:78 is a header comment; I searched for a later 4-line mode and found none, but did not read the file whole.
- Sound mixing, Bluetooth audio and the Pi graphics chip (a v3d.rs): only searched. How much drawing they carry is not established.
- About 1,096 comment lines say "owed"; roughly 85 carry a named item. Only those that surfaced in the areas above were followed.
- Lines cited by name without a number (put_stat, getdents, MAX_IOAPICS and similar) were seen but the line was not kept.

## NOT READ

Nothing below was read through. "Searched" means only constants and tell-tale words were looked for.
- Searched only: `video/` (162k lines), `drivers/` (138k, with xhci, ehci, gpu, bt, usb), `wifi/`, `install/`, `audio/`, `clock/`, `fs/` apart from FAT reads and headers.
- Searched only: `arch/aarch64/` apart from parts of syscall.rs and sched.rs (118k lines), and most of `arch/x86_64/` outside syscall.rs, sched.rs and linuxabi.
- Linux layer, only skimmed: vm.rs from line 420, elf.rs, signal.rs, ldso.rs, remap.rs, exec.rs, keys.rs, history.rs, writepause.rs, filewait.rs, cow.rs.
- `unaos/libs/sys`, `libs/fs`, `libs/net`: tell-tale words only. `libs/media`, `libs/cad`, `libs/ml`, `libs/text`, `libs/vcs`, `libs/web`: not looked at.
- `unaos/crates/bootloader`, `boot-info`, `net`: tell-tale words only. `rast`, `xusb-fw` and the `user-*` programs: not looked at.
- `docs/dev/QUEUE.md` and the ledgers: a few searches only, so cures in progress are under-reported.
