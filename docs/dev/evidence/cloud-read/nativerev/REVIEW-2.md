THE CURES AT aba3069a35: 4 OF 7 CLOSED; NEW FAULTS: a child's input may never end when its parent ends first; std-check's LACKS can hide a broken layer; SAFE TO BOOT: YES.

Same terms as REVIEW-1. "Ran" means on the author's test kernel, with my changes to it where said. Nothing ran on UnaOS. Layer files are under
`unaos/std/library/std/src/sys/`; `syscall.rs` is the kernel's `arch/x86_64/syscall.rs` at `cad484287`.

## The seven

| Item | Now | Seen |
| --- | --- | --- |
| 1 stderr empty | CLOSED | ran: plain `output()`, stdout alone, stderr alone and both piped are each Unsupported; with `stderr_to_stdout()` both arrive |
| 2 inherit | NARROWER | ran: plain `status()` and `spawn()` are Unsupported before anything starts. Inherited output has a gap, fault A |
| 3 cut character | CLOSED | ran: `flush` is an error. Unflushed output is lost at the end of the program, as on every system |
| 4 newline in a name | NARROWER | ran: writing and reading such a name are errors. Another program's file can still show as two; only the kernel can cure that |
| 5 large listing | NARROWER | by reading: two equal readings, else an error. A folder that changes and changes back is not seen; the page should say so |
| 6 no login | CLOSED | ran: 8 FAILs that name the cause; the two NotFound checks no longer pass for a wrong reason |
| 7 file creation | CLOSED | by reading, one call; ran on FAT |

## Faults, worst first

**A. Inherited output can still go missing with Ok** (what is left of item 2). `pal/unaos/mod.rs`, `output_is_piped`, asks the kernel about the program's own pipe. The
kernel lets the program run first, then looks up its icon, which can read the disk (`fs/appres.rs:351-395`), and only then gives the pipe its name
(`syscall.rs:31008`). Until then the answer is "no pipe". Ran with a 50 ms delay in the naming: a program that starts a child at once got Ok and the
child's line was missing from the pipe. The source comment admits it; BUILD-1's list of wrong Oks does not. **Cure:** in the kernel, name the pipe
before the icon lookup; that leaves a few instructions. Add it to BUILD-1's list.

**B. New: a child's input may never end.** `pipe/unaos.rs`, `Drop`, now tries once and leaves the rest to a later read or wait. If the
parent does neither and ends, the child waits for ever. Ran: the parent wrote 32 bytes, closed the pipe and ended; the child was still waiting. The old
code tried for 10 s (by reading). **Cure:** `Drop` tries for those 10 s again, then leaves it owed as now.

**C. LACKS hides real failures.** `said()` in std-check turns every Unsupported into LACKS, in every check. Ran with the pipe-write call answering
"not supported": 12 passed, 18 lacking, **0 failed, exit 0**, with nearly every process check broken. With all path calls missing, one FAIL. **Cure:** LACKS only in the checks
where UnaOS is known to lack something; elsewhere Unsupported is FAIL. Until then, only the exact counts in BUILD-1 are a pass, not "0 failed".

**D. A refusal that is too wide.** Every child now gets a pipe, so a child whose output goes to the console believes it is piped and cannot start a
child of its own with inherited output. By reading. It is an error, not a wrong Ok. **Cure:** one sentence in the page.

## The two choices

**`stderr_to_stdout()`**: right form. Motor OS has the same kind of trait (`os/motor/process.rs`), unstable, in the same syntax. Its contract is
true: one stream, in the order the kernel got it, no `Child::stderr`. Motor's feature has a tracking issue; ours says `issue = "none"`, which Solid
also does. Whether upstream takes it is theirs to say; I see nothing in its form against it.

**Refusing inherited stdin by default**: honest, and right today. The start call takes a path, words and one pipe flag (`syscall.rs:30894-30910`), and the child reads
only its own input queue (`sys_input_wait`, 6075), which only the keyboard focus or its parent's pipe fills. There is no truer option in std: giving an
ended input instead would be a quiet lie. The price is real: ordinary programs that call `status()` or `spawn()` need one more line, `.stdin(Stdio::null())`.
The cure is a kernel that shares the parent's input.

## Who is right about the bare name

The author. In the kernel shell a bare name without the windowed note goes to `run_image` (`shell.rs:7570`, `exec_detaches` at 9183), whose limit is 5 s
(6801). REVIEW-1 was wrong. `bg` (6331) has no limit, and Midden starts programs through the start call with a pipe (`user-midden/src/main.rs:813`), also without one.

## Build

Clean, offline, in two differently named folders with the printed RUSTFLAGS: **identical** (std-check `8b0957a0`, std-child `bec1b565`), and no
build path inside. `elf-entry-check.sh` passes both; rustfmt is clean. std-check gave exactly BUILD-1's counts: 16/14/0 without the wait call, 20/10/0 with it, 19/11/0 with
it and piped, two fewer passes on FAT.

## The wait call, against `exec-waitpid` at `63f2667bc8`

It fits. `abi-check.sh` holds 92 comparisons there: number 82, both flags and kinds, and the 16-byte `WaitStatus`. By reading `sys_wait_pid` and
`waitpid.rs`: still running is EAGAIN only with WAIT_NOHANG; pid 0 is ECHILD, which `can_wait` takes as "the call exists"; the status is written only on 0;
all 64 bits of the exit value arrive; the child's pipe is at its end once the wait returns, so the layer can give it back. The start call can now also
answer ENOMEM, which passes through as an error. Not run against that kernel.

## New silent wrong successes

None beyond A and the four the author names, which are real and stay. B is a hang, not a wrong answer.

## Not checked

Any start on UnaOS; the real wait call; how long the gap in A is on hardware; std's own tests; aarch64.
