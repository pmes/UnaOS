# LDSO: what the dynamic loader core was refusing (SR2137 onward)

`unaos/libs/sys/ldso_core`, judged under its host runner `ldrun`, loopback only, on the build container. `design.md` holds the two designs
that were asked for first (RELRO, TLS) as they were sent.

## The probe: fixtures/mini
A freestanding libc of one page (`libmini.c`) and a program over it, built by clang and ld.lld at test time. `tests/mini.rs` runs it.
No musl target is installed on this host, so `dyn_probe` (tests/host.rs) is NOT RUN here and cannot judge these cures.

## SR2137: the header table
rustc 1.101 nightly's `librustc_driver` and `libLLVM` have been through BOLT. Their `e_phoff` is 92,274,688 and 146,800,640. The loader took
a table that ends within the first 64 KiB of the file and said `program-header table out of range`: `rustc` was refused before anything
else. Red with that line, green after; go-red below.

## SR2138: RELRO given up
What the loader stores while relocating (GOT, constant tables of pointers) lies in pages the linker marks PT_GNU_RELRO: read-only once
that is done. They stayed writable. Now the program's own thread takes the write access away, by `mprotect`, from the loader's
trampoline: at its entry before any code of the program, and after each `dlopen` before the new object's constructors. The list it goes by,
and the constructor and destructor lists, are in pages of their own, and those are the last range on the list.
Range: PT_GNU_RELRO's, both ends rounded down to a page, as glibc 2.39 does (strace: 0x3dd0+0x230 -> 0x3000, 4096).
A refused mprotect ends the program with a line on fd 2 and status 127.
Not covered: the trampoline's data page (function pointers of the gates, `dlerror`'s string) stays writable. `dlopen` from two threads at
once shares one PENDING slot (SR2140).

## SR2139: TLS of a dlopened object in every thread
Measured on glibc 2.39: a general-dynamic object's block is made by each thread at its first access (generation 1 -> 2 in a thread
older than the dlopen); an initial-exec object's image is written by dlopen into the running threads.
Here the room is in every thread already, all zero, so each thread copies the image in at its first `__tls_get_addr` and sets its own flag, a
word beside the block. Nothing is allocated, nothing is locked, a thread started later goes the same way.
An initial-exec object cannot wait: its image goes into the template and every running thread, whom the host names
(`Space::thread_pointers`). A host that cannot name them refuses such an object by name unless its image is all zero.
Which dlopened objects are initial-exec, looked at with readelf: proc-macros 0 of 9 (8 from the seat's build trees, one built here).
`librustc_driver` is (234 TPOFF64, DF_STATIC_TLS), and `rust-lld` uses it for its own block; both come in at start-up, not by dlopen. `libLLVM`
is not. Not looked at: the musl builds of any of them (none here), and proc-macros of other compilers.
Found on the way and cured: the image was taken from the file, so a relocation inside it (a `thread_local` pointer) was lost, for start-up
objects too (none of the toolchain's objects has one); and an object refused by `dlopen` was found "loaded" at the second try.

## Red before, on the loader of 54bb45f79
    relro:            data=1 relro=1        RELRO store done, exit 0
    relro-dl plug.so: ctor_could_write=1 data=1 relro=1 gotplt=1
    tls plug.so:      older thread=0 ... pointer=0
    tls plug_huge.so: static TLS surplus exhausted ... again=1
`gored.txt`: each cure undone alone. Two of the tests were too weak at first (a rounded-up end; a signal during the copy) and were
sharpened until they went red; the entries that say `ok` are those first tries.

## SR2141 to SR2144: the real toolchain
`ldrun` over the container's rustc 1.101.0-nightly (76456a688), its cargo and rust-lld, loopback only. They are glibc programs. The system's
libc.so.6 cannot be used (SR2144), so its STATIC libc.a was relinked as libc.so.6, which is what arroyo does with musl's.
What had to be cured for them to run, in the order met: SR2137, SR2143, SR2141, SR2142. What then ran, with RELRO given up and TLS filled by
each thread as in SR2138 and SR2139:

| job | result |
|---|---|
| `rustc --version`, `cargo --version`, `rust-lld -flavor gnu --version` | their version lines |
| `rustc hello.rs`, and its output under ldrun again | `hello sum=55` |
| a type error | E0308 printed, exit 1 (it unwinds through every object) |
| a proc-macro crate, and a program that uses it | `proc_macro: derived Hello for Probe`; one dlopen (RTLD_LAZY), two dlsym |
| the same with `-Zthreads=4`, five times | the same |
| `cargo build --offline`, a workspace of those two | built, its program runs |
| `cargo build --offline --locked -p ldso_core` in this tree | built: the loader's own crate |
| `cargo build --offline --locked -p unafs` in this tree | 2 min 29 s, 88 runs of rustc, 10 proc-macro loads (serde_derive 4, tokio_macros 4, thiserror_impl 2) |

The linker (`cc`) and the build scripts ran as ordinary host programs. `gcc-ld/ld.lld` finds its rust-lld through /proc/self/exe, which is
ldrun here: it says `lld-wrapper: executable has unexpected name`. A kernel must answer that link with the PROGRAM.
Red before: `relocation R_X86_64_IRELATIVE (37) refused`; `undefined symbol __cpu_indicator_init`, and with two versions `from
inside=2`; `DT_REL / DT_RELR refused`; SIGSEGV with the system's glibc.

## SR2145: the test of that
`tests/toolchain.rs` over `fixtures/gnu`. 7 s here. With llvm-objcopy hidden: `NOT RUN ldso_core::the_real_rustc_and_cargo_work_under_the_loader:
llvm-objcopy absent`. With SR2142 taken out: `undefined symbol __cpu_indicator_init`. `for-bench.md` is the note for the kernel's side: what it must
implement, the recipe of the relinked libc, the refusal table, the figures of the unafs build, the signal mask (SR2147).
