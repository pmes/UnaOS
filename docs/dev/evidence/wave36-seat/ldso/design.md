# LDSO: designs 1 (RELRO) and 2 (TLS of a dlopened object in every thread)

ALIGN
(a) CODEX: Kernel, seam shared-core (the compatibility box; no handler owns it). It loads the Linux programs self-build needs.
(b) BP-shape-2 / BP-ring3-7 / R104: everything lands in the ONE no_std core, unaos/libs/sys/ldso_core. Its two callers:
    the kernel's arch/x86_64/linuxabi/ldso.rs (KSpace) and the host runner src/bin/ldrun.rs (Host). Outside the core:
    only ldrun's optional trait method and fixtures/tests.
(c) Kept: BP-ring3-7 (one dynamic loader core), BP-shape-2 (one core both rings link). No row changes.
(d) LAWS 3 (one arc, no kernel source here), 4 (R131 design first), 5 (red first; a fixture on an entry its test runs).

WHAT THE KERNEL CALLS TODAY (linuxabi/ldso.rs; nobody else but ldrun): the trait Space; Loader::{new, load_program, dlopen,
dlsym, dlclose, dladdr}; fields objs (path base lo hi relocs tls tls_dist) and stats; Start {entry phdr phnum phent tramp};
elf::{parse, PT_INTERP}; PROT_*; SYS_DL*. Every one keeps its signature and meaning. The trait gains ONE method, WITH a
default body, so the kernel compiles untouched.

## 1. RELRO
Who changes the protection: the PROGRAM, from the loader's trampoline page, by plain mprotect(2) (syscall 10). Not a trait method.
Why: IFUNC resolvers (item 3: a real libc has them) are code of the program. Ring 0 may not call them, so they run in ring 3,
after the core has returned, and what they answer is stored in GOT slots that lie INSIDE RELRO. The protection must come after
that store. A trait method called by the core would come before it, so we would need a second mechanism for such objects.
The kernel already serves mprotect(10): sys.rs:809 -> vm.rs:736 (splits VMAs, reprotects resident leaves, flushes). So the kernel
face implements NOTHING for this cure.
Shape:
- Start.entry becomes a new trampoline entry `t_entry`; the program's own e_entry goes in a new data slot. t_entry keeps rsp and
  rdx, walks two zero-ended lists the loader left in its arena: (slot, resolver, addend) and (addr, len); then jumps to e_entry.
- dlopen: the same walk between the gate's return and the new constructors (t_run_pending), from two more slots.
- Range of an object: [page_down(base+vaddr), page_down(base+vaddr+memsz)). Measured on glibc 2.39 with strace: PT_GNU_RELRO
  0x3dd0+0x230 gave mprotect(base+0x3000, 4096, PROT_READ), which is this rule.
- mprotect refused: one line on fd 2 naming the loader, exit_group(127). Never a silent writable page.
- ctor/dtor lists are read before it, nothing in the core writes an object after its relocation (no lazy binding).
Consequence seen: AT_ENTRY is then the trampoline's entry (musl and glibc start-up do not use it).
Test (red first; needs clang + ld.lld only, no musl): fixtures/mini, a freestanding 100-line libc (own __libc_start_main that reads
AT_PHDR's PT_TLS, clone, write, exit) + an exe. The exe prints, writes an ordinary data word (control: must work), then writes a
.data.rel.ro word: the process must die of SIGSEGV. Same for a word of a dlopened object. Today both writes succeed.

## 2. TLS of a dlopened object in every thread
Measured on this host (glibc 2.39; a thread older than the dlopen, one younger, the caller):
- general-dynamic object: each thread's block is allocated lazily at its first __tls_get_addr; the old thread's dtv generation
  went 1 -> 2 at that access; every thread read the initial image.
- initial-exec object: same offset under tp in every thread, no generation change: dlopen itself wrote the image into the
  running thread's static block.
- musl's own loader is not on this host, so I claim nothing about it.
- Payload: 9 of 9 proc-macro .so I could find are general-dynamic, PT_TLS 0xd8 to 0xf0 bytes; none has DF_STATIC_TLS.
What our loader has that glibc's has not: the 16 KiB surplus is already INSIDE every thread's static block, zeroed, at the same
distance under tp, in threads that already run too. Only the initial image is missing. So: lazy INITIALISATION, no allocation.
- A dlopened TLS object gets its place in the surplus as today, plus one 8-byte flag word in the surplus (zero in every thread; the
  template keeps it zero for good).
- Its DTPMOD64 slots get the address of a 4-word record in the arena {tp offset, flag's tp offset, image, filesz}. A record address is
  positive, a start-up object's slot stays its negative tp offset, so the sign picks the road and start-up objects keep today's
  three-instruction path.
- __tls_get_addr, record road: flag set -> address. Else copy the image into this thread's own block, set the flag, address. Only
  the owning thread writes, so no lock, no generation, no race with a pthread_create under way, nothing to free at thread exit,
  no failure. dlopen no longer writes the template or the caller's block for such an object.
- An object reached by initial-exec (DF_STATIC_TLS in the group, or a TPOFF64 against it) cannot be lazy. It goes the glibc way:
  template + every running thread. New trait method, with a default:
      /// The thread pointers of every running thread of the program (the caller's included); None = this host cannot say.
      fn thread_pointers(&mut self) -> Option<Vec<u64>> { None }
  None and a non-zero initial image -> dlopen refuses by name instead of leaving other threads with zeros (an all-zero image
  needs no writing and loads). A later TPOFF64 against an object already loaded lazily is refused by name, as glibc does.
  ldrun: Some([caller]) when /proc/self/task has one entry, else None. Kernel: the bench can answer from its thread table; until
  then initial-exec plugins with .tdata are refused (today: right in the caller and later threads, silently zero in others).
- Not cured here, stays a refusal by name: surplus exhausted (about 70 proc-macros of this size in one rustc), TLS align > 64.
Test (red first): mini exe starts a thread that waits; main dlopens a plugin with `__thread int v = 5`; the OLD thread reads 5,
writes 9; a thread started later reads 5; main reads 5. Plus initial-exec plugin: loads single-threaded, refused by name
with a second thread running. Plus unit test of the core's thread_pointers road over a fake Space.
Today the old thread reads 0.

Size: about 60 lines of tramp.S, 120 of lib.rs, 10 of tls.rs, 10 of ldrun.rs; fixtures and tests besides. lib.rs is 1,378 lines
and the cap 1,500: the arena/list half moves to a new src/start.rs (same impl, no signature moves).
