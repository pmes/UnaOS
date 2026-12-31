THE std LAYER AT c5f13f4ca2: NO SHORTCUT FOUND; SILENT WRONG SUCCESS: 5: `Command::output()` answers Ok with an empty `stderr` and the child's error text inside `stdout`; BUILDS AS WRITTEN: YES.

Layer files are under `unaos/std/library/std/src/sys/`; kernel files are at `cad484287` under `unaos/crates/kernel/src/`, `syscall.rs` being
`arch/x86_64/syscall.rs`. "Ran" means on the author's test kernel. Nothing here ran on UnaOS.

## Silent wrong successes

1. **A piped stderr is accepted and is always empty.** `process/unaos.rs:249-250` hands out an empty pipe; the kernel has one stream
   (`syscall.rs:9654`). Ran: a child printing to both gave `stdout="to-stdout\nto-stderr\n" stderr=""`, Ok. The platform page (line 37) calls a
   separate stderr "Unsupported", which the code does not do. **Cure:** refuse a piped stderr in `spawn`. A caller who accepts the mix writes
   `.stderr(Stdio::inherit())`; std-check's `Command::output` check needs that line too.
2. **`Stdio::inherit()` does not inherit.** `process/unaos.rs:193-200` accepts it for all three. Input: the child gets its own empty input,
   so a windowless child that reads waits for ever. Output: it goes to the console, not to the parent's pipe. Ran: a grandchild's line was
   missing from the text its grandparent read, Ok. Inherit is the default for `spawn` and `status`. **Cure:** say both in the platform page
   (only the module header has part of it); a child's program cannot know it is piped, so there is nothing better to do in std today.
3. **A cut character at the end of output is lost.** `stdio/unaos.rs:129-133` holds the bytes and answers Ok; `flush` (138-140) answers Ok
   under the comment "nothing whole is ever held back". By reading. **Cure:** `flush` returns `NOT_TEXT` when `len > 0`.
4. **A file name with a newline is listed as two files.** The kernel's path check lets `\n` through (`unaos/libs/sys/pathauth_core/src/lib.rs`,
   `path_ok`, line 63) and lists one name per line (`fs/vfs.rs:4343-4363`); `fs/unaos.rs:549` splits there. Ran: writing `a\nb` succeeded and
   `read_dir` gave `["a", "b"]`. **Cure:** refuse `\n` in `pal/unaos/path.rs:41` beside NUL. Files made by other programs need the kernel to refuse it.
5. **A folder listing over 32 KiB that changes while it is read** can miss, repeat or cut a name with Ok: `fs/unaos.rs:540-545` continues at a
   byte offset, and the kernel makes the listing afresh for each call (`fs/vfs.rs:4265-4316`). Rare. **Cure:** one sentence in the platform page;
   the call offers nothing better.

## Other faults, worst first

6. **Without a login, nearly everything says "no such file".** `SYS_WHOAMI` answers ENOENT (`syscall.rs:30278`) and `home()` passes it on.
   `process/unaos.rs:168-180` asks for the home before every spawn, so an absolute program path fails too. Ran with that one answer changed:
   10 pass, 9 fail, all "no such file or folder"; the checks "a missing file is NotFound" and "a missing program is NotFound" still PASS, for
   the wrong reason. **Cure:** `home()` turns ENOENT into an error saying nobody is logged in.
7. **More work than needed to create a file.** `fs/unaos.rs:74-96, 325-343`: `File::create` and `fs::write` on a new file make a randomly
   named file, rename it, and on FAT delete it and start again. The kernel's TRUNC call creates or empties in one call
   (`fs/pathauth.rs:147-164`), which is what create-and-truncate means. **Cure:** use that one call when both are asked. Keep the rename
   for `create_new` and for create without truncate, where it is needed.
8. **Ending a child's input can fail silently.** The kernel answers EAGAIN while the child holds the keyboard (`syscall.rs:31387`) as well as
   when its input is full. `pipe/unaos.rs:182-185` then retries for ever; `Drop` (206) gives up after 10 s and tells nobody; with a null stdin
   `spawn` kills the child after 2 s (`process/unaos.rs:254-259`). Only for a child that opens a window or does not read. **Cure:** state it
   in the platform page.
9. **Pipes run out.** The kernel has 8 for the whole system (una-abi:2661), given back when the output is read to its end or the launcher ends
   (`pipe.rs:72-90, 189-197`); a null stdin takes one too. The ninth start is EAGAIN. **Cure:** name the limit in the platform page.
10. **A program the kernel's loader refuses reads as "busy, try again"**: the kernel gives EAGAIN for both (`syscall.rs:31017`).
    **Cure:** in the kernel, ENOEXEC for a bad image.
11. **Special keys arrive as text** (`stdio/unaos.rs:64-71`): Ctrl+digit and PageUp (0x80-0x90) make `read_line` fail. Piped bytes look the same,
    so std cannot filter. **Cure:** a line in the platform page. Enter, open in BUILD-1, sends `\n` (`drivers/xhci/mod.rs:98`), which is right.
12. **Two sentences to correct.** `fs/unaos.rs:5` says the kernel cannot make a folder; it can, as the missing parent of a file it writes
    (`PATH_W_MKDIRS`, `fs/pathauth.rs:130-146`). The platform page should say, as BUILD-1 does, that `status()` starts the child before it
    answers Unsupported.

## Shortcuts

None found: no case made for the test programs, no made-up answer, no stub that says Ok apart from item 1. Call 82 does not exist at
`cad484287` (81 is the last); the layer has real code for it and says Unsupported until then. Threads, network, locks, permissions and `sync_all`
say Unsupported; the kernel has threads and sockets, so those are work not yet done, and the page says so.
All other calls, layouts, limits and error numbers I compared with the kernel's code agree, including heap, lost pipe bytes, offset writes and random.

## How far the test kernel can be trusted

It shows that std agrees with una-abi's text for a logged-in user on a native volume, and no more. It differs from the kernel in these ways:

- it answers call 82 (only with `--wait`); a child's status is there at once;
- rename works everywhere; the kernel refuses it on FAT (`fs/vfs.rs:4443`);
- no permissions, so never EACCES, and no names hidden from a listing; there is always a user, and the clock is always set;
- input holds 64 events, not 32; end of input is always accepted; no EAGAIN for a focused child; no limit of 8 pipes;
- more than 32 arguments is EINVAL, not E2BIG; no 4 KiB limit on the argument page; storage is never busy or full;
- Linux loads the program: the kernel's segment, stack, memory-room and program-trust (`fs/apptrust.rs:350`) checks never run.

**The 19 checks.** I ran them: 17 pass and 2 fail without call 82, 19 pass with it, 3 fail when pipes lose bytes. Each can fail. Weak ones:
"two hash seeds differ" passes with a constant seed, because std adds one each time (the source admits it); the two NotFound checks (item 6;
**cure:** use absolute paths and first show that an existing file opens); "args" only wants a name. If the clock is unset, `SystemTime::now`
panics and the run ends at check 5 with no summary (**cure:** put that check last).

## Build

Built from clean, offline, as BUILD-1 writes it. A second clean build in the same folder is byte-identical (std-check `81b36bc9`, std-child
`fbfaf49e`). In a differently named folder the bytes differ, and the files contain that folder's path; compare hashes only between equal paths.
`abi-check.sh`: 84 comparisons hold. It fails, exit 1, with one number changed in una-abi, one changed in unaos-abi, or one constant removed;
`lay.sh` then stops. `mkpatch.sh` writes the same `std.patch` again.

## Their standards

The layout is the one Motor OS uses. The patch is +98 -2 in 23 files and I found no line to spare. rustfmt is clean with the author's settings, no line is
over 100. In `unaos-abi`, `SPAWN_ARG_MAX` is unused: remove it. The crate holds numbers, constants, layouts and its own comments, nothing
else from una-abi. Licence commit `a4f76c35dc` is right: both texts equal the toolchain's, no GPL line remains in what would be offered. As the author
says, `unaos-abi` must be on crates.io first.

## Target file and loader

By reading `elf.rs:126, 268`, the kernel accepts both files: fixed address 0x10000200000, 4 segments, none both writable and executable, 1 MiB stack,
entry in the code segment, no relocations, no thread-local segment. `elf-entry-check.sh` passes both.

## Three likeliest failures at the first real start

1. **The home is on a FAT volume, or nobody is logged in.** On FAT, "create_new" and "rename" fail with Unsupported; with no login, item 6.
2. **Starting the child.** `std-child.ELF` missing from `/apps`, or refused: EACCES from permissions or program trust, EAGAIN from the loader (item 10).
3. **The clock is not set:** the run ends at check 5.

Start it by its bare name. The shell's `run` verb stops a program after 5 s (`shell.rs:6801`), and std-check must not depend on that. **Cure:** say so
in BUILD-1's instructions.

## Not checked

Any start on UnaOS or QEMU; the real call 82; aarch64; keyboard input; where the console text appears on screen; std's own tests (BUILD-1's
295 and 141 are the author's; I did not run them again); tidy, clippy and their documentation build; whether una-abi moved after `cad484287`;
whether every filesystem driver accepts `\n` in a name (the native one has no check that I found).
