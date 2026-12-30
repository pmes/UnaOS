# ldso_core, for the bench (branch exec-rmbp-ldso over trunk 54bb45f79; SR2137 to SR2147)

## 1. Two facts first
- **What was judged is glibc, what you stage is musl.** This container has only the gnu-hosted rustc 1.101.0-nightly (76456a688) and
  cargo. No musl target, no musl rustc. `dyn_probe` is NOT RUN here. So your LDRUN-MUSL.md run is the first judgement of these cures on
  the staged payload. Column 4 of the table in section 6 says what a musl toolchain would not meet.
- **No cargo is staged.** arroyo's build_selfbuild6_x86 takes rustc, rust-lld and std from the musl rustc tarball; cargo is another
  component and nothing fetches it.

## 2. What the kernel face must implement
| cure | file, method | what |
|---|---|---|
| header table anywhere (SR2137) | none | rebuild. `ldso::wants` parses ONE page, so a PROGRAM with a far table is not seen as dynamic; a library is fine. rustc's own `bin/rustc` is not such a program here (the driver and LLVM are) |
| RELRO (SR2138) | none | rebuild |
| TLS in every thread (SR2139) | linuxabi/ldso.rs, `impl Space for KSpace`: `fn thread_pointers(&mut self) -> Option<Vec<u64>>` | OPTIONAL. Return the FS base of every live thread of the process, the caller's too (the core adds the caller's if missing). Default None. Until then a dlopen of an object with initial-exec TLS and a non-zero image is refused on UnaOS: `its TLS is initial-exec with an initial image, and the threads already running are not known`. No proc-macro measured is one (0 of 9) |
| IFUNC, own versions, RELR, foreign libc (SR2141 to SR2144) | none | rebuild |
No public signature you call has changed. `Start.entry` is now the trampoline's `t_entry` (it jumps to the program's own), so
`[ldso] load ... entry=` prints an address inside the trampoline page, and AT_ENTRY carries it. musl and glibc start-up do not read AT_ENTRY.
The core was checked here for unaos/x86_64-unaos.json with default-features = false. The kernel itself was not built.

## 3. The trampoline: bytes and the calls it makes
`tramp_bytes.rs`: 384 -> 744 bytes (still one page); every T_* offset moved, all taken by name. Data page: two new slots,
0x68 DATA_REAL_ENTRY and 0x70 DATA_WALK. DATA_PENDING (0x58) now holds the address of a record, not of a constructor list. New or
changed code: t_entry and t_walk (new); t_run_pending, t_dlsym, t_tls_get_addr (changed). Kernel and trampoline are one build: nothing
else has to move together.
- `mprotect(addr, len, PROT_READ)`, page-aligned both ways, once per object and once for the record's own pages; from the program's
  thread, at entry before libc has run (no TLS yet) and after each dlopen. A range can cross mappings (file pages, then the anonymous
  .bss tail). Read against yours (sys.rs:809, vm.rs:736 to 756): it takes the shape. `mapped_all` allows it, `protect` splits both ends and
  sets every VMA between, `leaf_range` reprotects what is resident, `flush` follows. When a process runs on more than one core, that flush
  has to reach the others: a stale writable entry would leave RELRO open there.
- Refused: a line on fd 2, `ldso: mprotect of a RELRO range was refused`, exit_group(127).
- `write` and `exit_group` only on that road. No other new system call: the TLS copy makes none.
- 0x4000_0000_0000_0000 (DLSYM_RESOLVER) in what gate 7505 returns: "call this resolver". Negative answers (-errno) pass as before.

## 4. One signal mask per process (your signal.rs:21): a kernel fact to weigh
Seen with strace, glibc builds under ldrun:
- `rustc user.rs` with a proc-macro: the rustc process has 6 threads; pthread_create and thread exit do it all: the creating thread
  `SIG_BLOCK ~[]`, clone, `SIG_SETMASK old`; the new thread `SIG_SETMASK old`; the ending thread `SIG_BLOCK ~[RT_1]` and is gone. Three of the
  threads create others (main, the compiler thread, the codegen coordinator), so two creators can be inside that window at once.
- `cargo build` of two crates: cargo 15 calls from main and 7 from its threads; all rustc runs together 441, most of them in their threads
  (69 threads made by threads); rust-lld 322.
- With one mask per process: A blocks (saves []), B blocks (saves "all"), A restores [], B restores "all": every signal of the process is
  blocked for good. cargo then never sees SIGCHLD or SIGINT. And an ENDING thread's block is never undone: on Linux it dies with the
  thread, on one shared mask it stays. The first needs two creators at the same moment: not seen in this short run (0 times); the second
  needs nothing but one thread that ends. musl's pthread code was not here to be watched.
- For this reason the loader does not mask signals in its TLS copy.

## 5. The numbers of a real run
`cargo build --offline --locked -p unafs` in this tree, cargo and every rustc under ldrun, 2 jobs, debug: 88 runs of rustc, 10 dlopens of
proc-macros (serde_derive 4, tokio_macros 4, thiserror_impl 2), all RTLD_LAZY (0x1), one dlsym each, plus one
`dlsym(RTLD_DEFAULT, "__pthread_get_minstack")` per rustc. 2 min 12 s to 2 min 29 s. Peak memory: 749 MiB summed over at most 9 processes at once
(RSS, shared pages counted in each); the largest single process 439 MiB, a rustc of 7 threads; rust-lld 73 MiB, 5 threads.
A small `rustc hello`: 11 objects, 81,104 pages mapped, 221,912 relocations, load 127 ms (debug build of the loader).
`gcc-ld/ld.lld` (the wrapper rustc hands to cc) finds rust-lld through /proc/self/exe: that link must name the PROGRAM. Under ldrun it names
ldrun and the wrapper stops: `lld-wrapper: executable has unexpected name`.

## 6. The refusal table
Loader of 54bb45f79, then after each cure the next one. "How often": objects or places in rustc + driver + LLVM + cargo + rust-lld +
ld.lld and the 8 system libraries they ask for.
| what was asked | what the loader said | how often | a musl toolchain meets it? | now |
|---|---|---|---|---|
| e_phoff past 64 KiB (BOLT) | `program-header table out of range` | 2: librustc_driver (92,274,688), libLLVM (146,800,640); so rustc and rust-lld | not known: depends on whether its driver went through BOLT; read e_phoff | SR2137 cured |
| DT_RELR | `DT_REL / DT_RELR refused` | 6 of 8 system libraries (libc 1,067 entries, ld.so 11, libm libdl libpthread librt 3 each) | no | SR2143 cured |
| R_X86_64_IRELATIVE | `relocation R_X86_64_IRELATIVE (37) refused` | libc 46, libm 21, ld.so 1 | no | SR2141 cured |
| a reference to an indirect function in another object | skipped: undefined, or 0 where weak | 5 to 33 names per object (libLLVM 33, cargo 24, driver 14) | no | SR2141 cured |
| own symbol in an older version | `undefined symbol __cpu_indicator_init`, or the newer one in silence | libgcc_s.so.1, so every program | no: the relinked libgcc_s has no versions | SR2142 cured |
| glibc's libc.so.6 without its ld.so | nothing: SIGSEGV | every glibc program | no | SR2144 refused by name |
| versioned symbols needed (DT_VERNEED) | served | 4 to 23 versions per object | fewer (GCC_3.x of libgcc_s) | served before |
| DT_RUNPATH with $ORIGIN | served | every program and the driver | yes (it had RPATH) | served before |
| RELATIVE GLOB_DAT JUMP_SLOT 64 TPOFF64 DTPMOD64 DTPOFF64 | served | driver: 106,213 / 1,176 / 394 / 265 / 234 / 7 / 6 | yes | served before |
| dlopen of a refused object, second try | a handle to an object never relocated | any | yes | SR2139 cured |
| TLSDESC, COPY, TEXTREL, DT_REL, preinit_array, TLS align > 64, dlsym of a TLS name | the first four and the last two by name; DT_PREINIT_ARRAY is passed over in silence | 0 in this toolchain | 0 in B360's probe for the first three | SR2146 open |
| more late TLS than the 16 KiB surplus | `static TLS surplus exhausted` | 0; a proc-macro takes 224 to 248 bytes, so about 65 in ONE rustc | yes | SR2146 open |

## 7. How the static glibc was relinked as a shared object (fixtures/gnu/build.sh does exactly this)
Beside arroyo's musl recipe, which is `ld.lld -shared --whole-archive libc.a` and little else, because musl's archive is PIC with ordinary symbols:
1. copy libc.a; delete malloc.o, cxa_thread_atexit_impl.o, inet_ntoa.o (local-exec TLS, R_X86_64_TPOFF32, not allowed in a shared object)
   and dl-reloc-static-pie.o (it would relocate the library again);
2. rename `_dl_find_object` and `dl_iterate_phdr` in their members, so that the loader's dl_iterate_phdr is the one that is found;
3. set every HIDDEN global symbol of the objects to default visibility (unhide.py: 7,000 symbols), or nothing is exported;
4. compile shim.c (`-fPIC -ftls-model=initial-exec`): a plain malloc family, __cxa_thread_atexit_impl, inet_ntoa, `_dl_find_object` over
   dl_iterate_phdr (GCC's unwinder asks it; without it every panic aborts), an empty _dl_relocate_static_pie, _start, __xmknod, mallinfo;
5. `ld.lld -shared -Bsymbolic --dynamic-list=<the malloc family> --eh-frame-hdr -z now -z norelro -soname libc.so.6 crti.o
   --whole-archive libc.a libm.a --no-whole-archive shim.o libgcc.a libgcc_eh.a crtn.o`. The malloc family must stay replaceable: rustc brings
   jemalloc and frees what libc allocated. No RELRO: static glibc writes its own tables during start-up;
6. empty libm.so.6 libdl.so.2 librt.so.1 libpthread.so.0 ld-linux-x86-64.so.2; the system's libgcc_s.so.1 and libz.so.1 as they are.
Point 5 may matter to you: your relinked musl libc.so DOES have RELRO (lld's default) and is now protected before its start-up runs. If a
rebuilt `dyn` dies of SIGSEGV inside libc.so, look there first and link it `-z norelro`. Not seen: there is no musl here.
(It is also a way to run the GNU toolchain on UnaOS, should no musl cargo be had. Nothing is proposed.)

## 8. To run it
    cargo test -p ldso_core                      mini 14, toolchain 1 (about 7 s), host 2, unit 6
    ldrun -L <libs> [--stats] <program> ...      LDRUN_TRACE=1 names every dlopen and dlsym
