# What arroyo needs: every external program of eight verbs

Read at 54bb45f79 (`unaos/arroyo` 15,468 lines, `unaos/builder`, `unaos/scripts`). Host work: no product code changed.
The rows behind every number are in `tools.tsv` (verb, program, file, line, use, mark; then `when` and `command`).

How it was read. `shread.py` is a lexer for bash: it enters `$(...)`, `<(...)`, double quotes, here-documents and
`case`, so a call hidden in a pipe or a substitution is a row. `inventory.py` starts at a verb's function, follows
every function, script, Python program and Rust `Command::new` from there, and writes `tools.tsv`. `tables.py` prints
the tables below. The code path of each verb was also read by eye. A site is one command in the source, not one start
of a process.

How it was checked.

- `./arroyo gates` ran under `strace -f -e trace=execve`, sealed to loopback: 801 programs started, 21 distinct tools,
  **none of them missing from the table**. The table names five more (`basename cp sha256sum shasum tar`): they sit on
  the dirty-tree branch, on `gates --selftest`, and on branches this run did not take.
- `./arroyo host-tests`: the head of the verb was traced (60 s, then stopped: the whole suite is hours, and it was
  run today). arroyo starts python3, `test-count.py` starts `git rev-parse`, `cargo metadata`, `git grep` and `cargo
  test`, as the table says. Then four crates whose tests start programs were run whole through `test-count.py CRATE`
  under strace: git_core (passed 35, not_run 0, failed 0), amber_core (10, 1, 0), helm (24, 0, 0), una-card (0, 2, 0).
  Every program their tests started is a row, except `partx` and `blkid`, whose rows say "(named by a variable)". The
  other crates' tests are read, not observed.
- `esp-x86`, `check`, `test`, `esp-arm`, `esp-jetson` and `kernel8` were NOT run. They are read, not observed.

Marks: **a** stage a Linux binary on UnaOS; **b** replace with native code; **c** not needed on the machine.

## 1. The answer for esp-x86

509 sites, 62 programs. They fall apart like this:

| part of esp-x86 | sites | what it is | mark |
|---|---:|---|---|
| Linux-ABI fixtures (`build_selfbuild*`, `_lnx_*`, `_sb_*`) | 210 | builds tcc, musl, busybox, lld, and fetches rustc, to put them ON the card | c |
| the ring-3 programs (`build_user_*_x86`, `user_elf_window_check`, `elf-entry-check.sh`) | 175 | 17 ELFs through one shape, written out 14 times | b |
| the gates on the kernel ELF (`.rodata` gate, symbols, `banner-cert.sh`) | 37 | | b |
| the card image (unafs, una-card, mica, trust, firmware) | 31 | only with `UNAOS_UNAFS=1`, which the flight line sets | b |
| fonts (`apt-get`, `curl`, `dpkg-deb`, `ar`, `tar`) | 19 | the pin check of `fonts/`, and a fetch when a Noto face is not on the host | c, the pin check b |
| the source tar (`git archive`, `gzip`) | 9 | | b |
| the rest | 28 | git sha, sha256, builder, linker | a, b |

So 210 of 509 sites, and all of `make cmake ninja gcc g++ clang ld.lld strip readelf rustup`, exist only to build the
toolchain that UnaOS already has once it is building itself. They do not stop the verb today: every product is skipped
by name when its tool is missing.

What must run on the machine is five programs, all from the Rust toolchain:

| program | why | static upstream? |
|---|---|---|
| `cargo` | 20 sites every run, 27 starts; 7 more sites for the card | no static build shown here. 36.1 MB here, needs libc, libgcc_s and libdl |
| `rustc` | started by cargo; 39 sites of arroyo's own | no: it is dynamic by design (SELFBUILD6.md: `librustc_driver` 301 MB, 265,481 relocations) |
| `rust-lld` | the `linker` of both x86 target specs | inside the rustc archive. The musl one is an ET_EXEC of 141 MB span, refused by the image window (SELFBUILD6.md); the static-PIE `LLD.LNX` the card already carries is the one to give that name |
| a host linker under the name `cc` | see section 2 | replace by `rust-lld` with 4 lines of cargo config |
| `llvm-objdump` | the ring-3 entry gate | 1.5 MB here plus `libLLVM.so` of 208 MB. Component `llvm-tools` |

Everything else on that path is marked **b**.

### How much of each tool is really used (esp-x86, fixtures and fetches left out: 280 sites)

| tool | sites | what is used of it |
|---|---:|---|
| rustc (by arroyo) | 39 | `--print sysroot` and `-vV` only, to find the llvm-tools folder; one `-V` for the date. It never compiles from the script |
| tr | 37 | 35 are `-d ' \n'` or `-d ' '` behind od and wc; two lower-case |
| awk | 33 | 19 are `/host/{print $2}`; 4 take the first field; the other 10 are one row or key out of a small table. No `getline`, no `system()` |
| od | 26 | 4 bytes for the ELF magic, 2 bytes at 18 for `e_machine` |
| mkdir, rm, cp | 31 | `-p`, `-rf`, plain |
| llvm-objcopy | 15 | 14 `--strip-all`, 1 `-O binary --only-section=.text` |
| wc, head | 21 | `wc -c`, `wc -l`, `head -c 4` |
| git | 8 | `rev-parse` 4, `diff` 2, `archive` 1, `describe` 1 |
| python3 | 3 | 14 lines (ELF window), 58 lines (entry gate), 56 lines (witness owners) |
| llvm-nm | 3 | the symbol table twice, the global read-only symbols once |
| cut, sha256sum, shasum, dirname, basename, cat, find, stat, du, sort, sed, grep, tail | 25 | one-line uses; sed is one `s/^/ /`; grep is one byte-string count |
| mkfs.vfat, mcopy | 2 | `tools/una-card/src/main.rs:90` and `:95`; format FAT32, copy two trees |
| gzip | 1 | `-9` on the source tar |

## 2. Five things the kernel seat should know

1. **Cargo needs a host linker.** The kernel and the bootloader pull in build scripts and proc-macros (`const_fn`,
   `rustversion`, `uefi-macros`, `ptr_meta_derive`), and `builder`, `una-res`, `unafs`, `mica`, `una-card` are host
   programs. Rustc links all of these with `cc`. No C is compiled: on Linux no crate of these graphs uses the `cc`,
   `cmake`, `pkg-config` or `bindgen` crates, and their build scripts start only `rustc`. (Read from `cargo metadata`
   and the `build.rs` files.) So the need is a linker, not a C compiler, and `rust-lld` with musl's own crt files does
   it; SELFBUILD6 linked a proc-macro this way on the host; the four config lines were not tried here. The traces here show the chain: rustc, `cc`, `collect2`, `ld.lld`.
2. **Rustc is started about 107 times only to be asked where it lives.** Six starts for each of 17 ring-3 programs
   (`TOOLBIN` 2, `emit_user_syms` 2 for sixteen of them, `elf-entry-check.sh` 2), and 7 more. On UnaOS each start loads
   the 301 MB driver (SELFBUILD6.md: 72 ms on the host, 40 MiB resident). Asking once removes them.
3. **Every ring-3 program costs 21 to 28 processes besides cargo**, some 430 for the 17 (counted from the functions, not
   run). That is the pipe and process load the script brings, on top of cargo's own.
4. **A machine built from SRC.TGZ cannot make the next SRC.TGZ.** `pack_source_along` (`arroyo:9815`) needs a git
   checkout and else warns and writes nothing. The extracted `/SRC` has no `.git`, so a card built on UnaOS would not
   carry its source, and the card after it could not be built. Step 5 below must cover this case.
5. **esp-x86 reaches the network by default**: three pinned `git fetch`, the LLVM and rustc archives and the Noto
   packages by `curl`, one `apt-get`, and the builder's `curl` for test samples. Each failure is survived, but the verb waits for it.

## 3. Bash

`dash` and busybox 1.36.1 `ash` (the one in this container) both refuse arroyo at line 4911, the first array the parser
meets inside a function. Counted over the code, comments left out; the middle column is what esp-x86 itself reaches.

| feature | arroyo whole | esp-x86, fixtures left out | esp-x86 fixtures |
|---|---:|---:|---:|
| `echo -e` | 795 | 155 | 0 |
| `(posix-ish) local` | 391 | 81 | 32 |
| `array a=(..)` | 58 | 8 | 2 |
| `array use ${a[..]}` | 55 | 10 | 1 |
| `${v/pat/rep}` | 50 | 1 | 0 |
| `(posix) << here-document` | 14 | 1 | 1 |
| `+= append` | 11 | 0 | 0 |
| `${v:off:len}` | 11 | 1 | 1 |
| `<<< here-string` | 8 | 0 | 0 |
| `for (( ))` | 7 | 0 | 0 |
| `(posix) trap` | 3 | 0 | 0 |
| `$'...'` | 2 | 0 | 0 |
| `<(..) >(..)` | 2 | 0 | 0 |
| `compgen` | 2 | 0 | 0 |
| `read -d or IFS=.. read` | 2 | 0 | 0 |
| `(( )) command` | 1 | 0 | 0 |
| `[[ ]]` | 1 | 1 | 0 |
| `trap .. RETURN` | 1 | 0 | 0 |
| `BASH_SOURCE` | 1 | 0 | 0 |
| `exec {fd}>` | 1 | 0 | 0 |
| `pipefail` | 0 | 0 | 0 |

What a small shell lacks, tried here with `shellfeatures.sh`: dash fails arrays, `[[ < ]]`, `<(..)`, `<<<`, `for ((`,
`${v//a/b}`, `${v:0:3}`, `+=`, `pipefail`, `trap RETURN`, `read -d`, `${v,,}`, `${!v}`, `compgen`, `exec {fd}>`,
`BASH_SOURCE`. Busybox ash takes `<(..)`, `${v//a/b}`, `${v:0:3}`, `pipefail` and `read -d`, and still fails arrays,
`[[ < ]]`, `<<<`, `for ((`, `+=`, `trap RETURN`, `${v,,}`, `${!v}`, `compgen`, `exec {fd}>`, `BASH_SOURCE`. Arrays are the
one that matters: 58 made, 55 used. `coproc`, `mapfile`, `shopt` and `PIPESTATUS` are not used at all. The scripts
`banner-cert.sh`, `elf-entry-check.sh` and `make-pi-img.sh` parse under ash; `knob-parity.sh` does not.

Porting arroyo to a small sh is not on the road: 7,485 of its lines are the knob map, and the builder already has its
own copy of that map for x86 (`builder/src/main.rs:372-1223`).

## 4. Python and awk

No Python file or here-document on any verb's path imports anything outside the standard library.

| program | lines | verbs |
|---|---:|---|
| `unaos/scripts/appearance-check.py` | 338 | check, gates |
| `unaos/scripts/arch-check.py` | 223 | check, gates |
| `unaos/scripts/attrkeys-check.py` | 156 | check, gates |
| `unaos/scripts/blueprint-check.py` | 206 | check, gates |
| `tools/firmware-census.py` | 160 | check, gates |
| here-document or -c at `unaos/arroyo:11311` | 88 | esp-jetson |
| here-document or -c at `unaos/arroyo:13101` | 1 | kernel8 |
| here-document or -c at `unaos/arroyo:3813` | 14 | esp-x86, test |
| here-document or -c at `unaos/arroyo:4202` | 43 | esp-x86, test |
| here-document or -c at `unaos/arroyo:4624` | 13 | esp-jetson, kernel8 |
| here-document or -c at `unaos/arroyo:4675` | 13 | esp-jetson, kernel8 |
| here-document or -c at `unaos/arroyo:9170` | 86 | check |
| here-document or -c at `unaos/scripts/append-position.sh:39` | 94 | check |
| here-document or -c at `unaos/scripts/branch-census.sh:74` | 248 | check |
| here-document or -c at `unaos/scripts/elf-entry-check.sh:38` | 58 | esp-x86, test |
| here-document or -c at `unaos/scripts/fc2-check.sh:78` | 814 | check |
| here-document or -c at `unaos/scripts/lba32-check.sh:90` | 273 | check |
| here-document or -c at `unaos/scripts/ledger-check.sh:48` | 997 | check |
| here-document or -c at `unaos/scripts/make-fat-img.sh:189` | 1 | test |
| here-document or -c at `unaos/scripts/spec-coverage.sh:43` | 332 | check, gates |
| here-document or -c at `unaos/scripts/test-roots.sh:83` | 410 | check |
| here-document or -c at `unaos/scripts/verb-roots.sh:42` | 38 | check, gates |
| here-document or -c at `unaos/scripts/window-parity.sh:14` | 1 | check |
| `unaos/scripts/k8-reach.py` | 497 | check, gates |
| `unaos/scripts/knob-leg-covered.py` | 62 | check |
| `unaos/scripts/lock-type.py` | 171 | check, gates |
| `unaos/scripts/mbench.py` | 1307 | check, gates, test |
| `tools/neutral-check.py` | 267 | check, gates |
| `unaos/scripts/nonet-check.py` | 333 | check, gates |
| `unaos/scripts/nonet-reach.py` | 164 | check, gates |
| `unaos/scripts/oneface-check.py` | 421 | check, gates |
| `unaos/scripts/orin-specscore.py` | 936 | check, gates |
| `tools/prefs-schema-check.py` | 305 | check, gates |
| `unaos/scripts/qemu_await.py` | 292 | test |
| `unaos/scripts/qmp_shoot.py` | 118 | test |
| `unaos/scripts/qmp_type.py` | 513 | test |
| `tools/deps-audit/run.py` | 559 | check, gates |
| `unaos/scripts/sanity-legs.py` | 241 | check, gates |
| `tools/status-check.py` | 425 | check, gates |
| `unaos/scripts/test-count.py` | 256 | host-tests |
| `unaos/scripts/witness-owners.py` | 56 | esp-x86, test |

awk: 117 sites in the source of all verbs. By feature (a site may have several): print one field 55, `-F` 26, `-v` 25,
`sub`/`gsub` 25, arrays 25 (loosely counted), `printf` 15, `index()` 14, `END` 14, `split()` 11, `match()` 9, `BEGIN` 2, one user function.
No `getline`, no `system()`: awk starts no program anywhere. sed: 28 sites, 23 `s///`, 5 `-i` (four of them in
`gates --selftest`), 4 `-n`.

## 5. The shortest road

Order: what blocks first is cut first, and esp-x86 still works on the host after each step. Lines are estimates of new
code; tests are extra. **B** is the builder crate (or a tool crate), **S** is the arroyo script.

| step | what | where | new lines | what it removes |
|---|---|---|---:|---|
| 1 | `cc` out: `linker = rust-lld`, `linker-flavor = ld.lld`, `link-self-contained = yes` for `x86_64-unknown-linux-musl` | a cargo config file | 4 | gcc as a linker |
| 2 | a knob that skips the Linux-ABI fixtures and the font fetch; the builder also takes a licence from `LICENSES/<family>.txt`, so `/system/fonts` of the running system can be its font folder | S 6, B 8 | 14 | 228 sites; all of make, cmake, ninja, gcc, clang, strip, readelf, rustup, curl, apt-get, tar, ar |
| 3 | `builder user-elfs`: one table (crate, script, features, stack), then cargo, strip, symbols, magic, window. Runs `rustc` once | B | 330 | about 165 sites; awk, od, tr, head, wc, python3 (1 of 3); 107 rustc starts |
| 4 | the witness-owners table as a function | B | 50 | python3 (2 of 3) |
| 5 | SRC.TGZ: commit, branch and dirty from `git_core::repo`, a tar writer, gzip framing over `git_core::deflate`; without a `.git`, pack the tree itself | B | 230 | git, gzip |
| 6 | FAT32 in `una-card`: lift `format_and_fill_fat` and `copy_tree` out of `builder/src/vm_image.rs` (the `fatfs` crate, already in the tree) | una-card | 60 | mkfs.vfat, mcopy |
| 7 | the kernel ELF's gates: `.rodata` code symbols, and `banner-cert` with its 115-row table moved to a file both read | B 230, S 10 | 240 | grep, sort, sed, cut, cat, llvm-nm |
| 8 | the card: trust pin, firmware pins, jobs, bootlist, sizes; the built `unafs` called by path, not 13 times through `cargo run` | B | 170 | du, find, stat, tail, sha256sum; bash's last work |
| 9 | the entry gate without llvm-objdump: an instruction-length reader for the two shapes and the first 64 bytes | B | 350 | llvm-objdump, python3 (3 of 3) |
| 10 | `builder esp-x86`: reads the knob line file, sets the git sha, calls 3 to 9 in order; `arroyo esp-x86` becomes one call to it | B 90, S 5 | 95 | bash |

About 1,540 lines new. The script then loses some 700 lines of functions, once `test` and `x86` call step 3 too (they
use the same `build_user_*`).

- After steps 1 and 2 the verb runs on a machine with bash, python3, git, one busybox-like tool box, mtools, dosfstools
  and the Rust toolchain. After step 8 it needs only the Rust toolchain, bash to start it, and python3 for the entry gate.
- **Steps 1, 2, 3 and 10 are the ones to take first.** Step 9 can wait for good if `llvm-tools` is staged.
- Step 3 must keep a section table in the stripped ELF: `una-res stamp` appends a section and refuses a file without one.
- Step 6 changes the card's FAT layout (cluster size, order). The kernel's reader must be run against it once.
- Step 3's symbols: `llvm-nm -C` demangles. Write the names as they are and demangle where they are read, or add
  about 300 lines.
- If nothing is cut at all, the other road is to stage bash, a tool box, python3 with its library (55 MB here), git, mtools and
  dosfstools as Linux programs. Static builds of bash and busybox are common upstream; that is general knowledge, not
  measured here. Every one of them is one more program for the kernel's table to satisfy.

The cores that already exist: `git_core` (repo, refs, deflate), `crypto_core::sha2`, `amber_core` (GPT, FAT32 format),
`elf_core::read_phdrs`. Not there: a tar writer, an ELF section and symbol reader, an x86 length reader.

## 6. The other verbs in one line each

- **check**: 444 sites. It runs `gates`, 13 more scripts, and 15 cargo sites (a type-check of every feature set, and host tests). The machine needs the cargo part only.
- **gates**: the host's: they judge the ledgers and the source against each other. 26 gates, 17 in Python, 9 in shell.
- **host-tests**: `test-count.py`, cargo and git. The tests themselves start oracles (python3, node, openssl, curl, chromium); the machine does not need them.
- **test**: the esp-x86 path without the card, plus QEMU, `lsof` and the typists. QEMU is not on the machine.
- **esp-arm**: 92 sites. The smallest media verb: three cargo sites, no python, no card. After step 3's checks are a function, it needs cargo and steps 5 and 7.
- **esp-jetson**: esp-arm plus five to eleven aarch64 programs plus a card by `make-pi-img.sh` (dd, mkfs.fat, mcopy, od) and one Python read-back.
- **kernel8**: the same card script, and `curl` for the Pi's firmware when it is not cached; the firmware must be carried.

## 7. One table per verb

`every run`: no knob needed. `git tree`: only in a git checkout, or only when it is dirty. `card`: `UNAOS_UNAFS=1`.
`knob`: another knob or app feature. `fetch`: something is not on the host yet. `fixture`: a Linux-ABI product.
`other host`: macOS, a BSD form, `--selftest`, or a typist's knob. Scripts and Rust tools a verb runs are counted in it.
`cc` and `rust-lld` are started by rustc; they have one row each. In `gates`, `host-tests` and `test` the mark is c for
the verb as a whole.

### esp-x86

| program | sites | every run | git tree | card | knob | fetch | fixture | other host | mark | first site |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| rustc | 51 | 40 |  |  |  |  | 11 |  | a:40 c:11 | `unaos/arroyo:3541` |
| rm | 49 | 2 | 1 | 2 | 2 | 3 | 39 |  | b:7 c:42 | `unaos/arroyo:2936` |
| tr | 41 | 33 | 1 | 1 | 2 |  | 4 |  | b:37 c:4 | `unaos/arroyo:3786` |
| awk | 39 | 30 |  | 2 | 1 | 2 | 4 |  | b:33 c:6 | `unaos/arroyo:3541` |
| mkdir | 36 | 17 |  | 1 | 3 | 2 | 13 |  | b:21 c:15 | `unaos/arroyo:2936` |
| cargo | 32 | 20 |  | 7 | 2 |  | 3 |  | a:29 c:3 | `unaos/arroyo:3776` |
| od | 30 | 26 |  |  |  |  | 4 |  | b:26 c:4 | `unaos/arroyo:3786` |
| cp | 28 | 1 |  |  | 2 | 2 | 23 |  | b:3 c:25 | `unaos/arroyo:3997` |
| grep | 18 | 1 |  |  |  |  | 17 |  | b:1 c:17 | `unaos/arroyo:4010` |
| llvm-objcopy | 16 | 15 |  |  |  |  | 1 |  | b:15 c:1 | `unaos/arroyo:3778` |
| git | 13 | 1 | 7 |  |  |  | 5 |  | b:8 c:5 | `unaos/arroyo:113` |
| wc | 13 | 10 | 1 | 1 |  |  | 1 |  | b:12 c:1 | `unaos/arroyo:3739` |
| its own fixture | 12 |  |  |  |  |  | 12 |  | c | `unaos/arroyo:4000` |
| head | 9 | 8 |  |  | 1 |  |  |  | b | `unaos/arroyo:3786` |
| sha256sum | 9 | 1 | 1 |  |  |  | 7 |  | b:2 c:7 | `unaos/arroyo:116` |
| cut | 7 | 2 | 1 | 2 |  |  | 2 |  | b:5 c:2 | `unaos/arroyo:116` |
| make | 7 |  |  |  |  |  | 7 |  | c | `unaos/arroyo:4020` |
| sed | 6 | 1 |  |  |  |  | 5 |  | b:1 c:5 | `unaos/arroyo:3563` |
| basename | 5 | 2 |  |  |  |  | 3 |  | b:2 c:3 | `unaos/arroyo:4258` |
| curl | 5 |  |  |  |  | 2 | 3 |  | c | `unaos/arroyo:4166` |
| ld.lld | 5 |  |  |  |  |  | 5 |  | c | `unaos/libs/sys/ldso_core/fixtures/dyn/build.sh:10` |
| ldrun | 5 |  |  |  |  |  | 5 |  | c | `unaos/arroyo:4307` |
| clang | 4 |  |  |  |  |  | 4 |  | c | `unaos/libs/sys/ldso_core/fixtures/dyn/build.sh:11` |
| dirname | 4 | 3 |  |  |  |  | 1 |  | b:3 c:1 | `unaos/arroyo:43` |
| python3 | 4 | 3 |  |  |  |  | 1 |  | b:3 c:1 | `unaos/arroyo:3813` |
| strip | 4 |  |  |  |  |  | 4 |  | c | `unaos/arroyo:4178` |
| tar | 4 |  |  |  |  | 1 | 3 |  | c | `unaos/arroyo:4168` |
| bash | 3 | 3 |  |  |  |  |  |  | b | `unaos/arroyo:1` |
| cat | 3 | 3 |  |  |  |  |  |  | b | `unaos/scripts/banner-cert.sh:313` |
| du | 3 |  |  | 1 |  |  | 2 |  | b:1 c:2 | `unaos/arroyo:4258` |
| llvm-nm | 3 | 3 |  |  |  |  |  |  | b | `unaos/arroyo:3550` |
| shasum | 3 | 1 | 1 |  |  | 1 |  |  | b:2 c:1 | `unaos/arroyo:116` |
| ar | 2 |  |  |  |  | 1 | 1 |  | c | `unaos/arroyo:4238` |
| configure (sh) | 2 |  |  |  |  |  | 2 |  | c | `unaos/arroyo:4020` |
| find | 2 | 1 |  |  |  | 1 |  |  | b:1 c:1 | `unaos/arroyo:10016` |
| gcc | 2 |  |  |  |  |  | 2 |  | c | `unaos/arroyo:15235` |
| ls | 2 |  |  |  |  |  | 2 |  | c | `unaos/arroyo:4258` |
| readelf | 2 |  |  |  |  |  | 2 |  | c | `unaos/arroyo:4156` |
| rustup | 2 |  |  |  |  |  | 2 |  | c | `unaos/arroyo:4106` |
| stat | 2 | 1 |  |  |  |  |  | 1 | b:1 c:1 | `unaos/arroyo:15166` |
| LLD.LNX or rust-lld | 1 |  |  |  |  |  | 1 |  | c | `unaos/arroyo:4256` |
| apt-get | 1 |  |  |  |  | 1 |  |  | c | `unaos/arroyo:10033` |
| cc (linker) | 1 | 1 |  |  |  |  |  |  | a | `rust-toolchain.toml:1` |
| chmod | 1 |  |  |  |  |  | 1 |  | c | `unaos/arroyo:4197` |
| cmake | 1 |  |  |  |  |  | 1 |  | c | `unaos/arroyo:4171` |
| dpkg-deb | 1 |  |  |  |  | 1 |  |  | c | `unaos/arroyo:10060` |
| gzip | 1 |  | 1 |  |  |  |  |  | b | `unaos/arroyo:9829` |
| id | 1 |  |  |  |  | 1 |  |  | c | `unaos/arroyo:10032` |
| llvm-objdump | 1 | 1 |  |  |  |  |  |  | a | `unaos/scripts/elf-entry-check.sh:37` |
| ln | 1 |  |  |  |  |  | 1 |  | c | `unaos/libs/sys/ldso_core/fixtures/dyn/build.sh:15` |
| mcopy | 1 |  |  | 1 |  |  |  |  | b | `tools/una-card/src/main.rs:95` |
| mkfs.vfat | 1 |  |  | 1 |  |  |  |  | b | `tools/una-card/src/main.rs:90` |
| ninja | 1 |  |  |  |  |  | 1 |  | c | `unaos/arroyo:4177` |
| nproc | 1 |  |  |  |  |  | 1 |  | c | `unaos/arroyo:15167` |
| rust-lld | 1 | 1 |  |  |  |  |  |  | a | `unaos/x86_64-unaos.json:9` |
| sh | 1 |  |  |  |  |  | 1 |  | c | `unaos/arroyo:4306` |
| sha512sum | 1 |  |  |  |  | 1 |  |  | c | `unaos/arroyo:15170` |
| sort | 1 | 1 |  |  |  |  |  |  | b | `unaos/arroyo:3560` |
| sysctl | 1 |  |  |  |  |  | 1 |  | c | `unaos/arroyo:15167` |
| tail | 1 |  |  | 1 |  |  |  |  | b | `unaos/arroyo:14955` |
| uname | 1 |  |  |  |  |  | 1 |  | c | `unaos/arroyo:15212` |
| yes | 1 |  |  |  |  |  | 1 |  | c | `unaos/arroyo:4073` |

### check

| program | sites | every run | git tree | knob | other host | mark | first site |
|---|---:|---:|---:|---:|---:|---|---|
| grep | 93 | 92 |  |  | 1 | b:10 c:83 | `unaos/arroyo:8599` |
| awk | 53 | 53 |  |  |  | b:7 c:46 | `unaos/arroyo:8583` |
| python3 | 30 | 30 |  |  |  | b:20 c:10 | `unaos/arroyo:8958` |
| dirname | 28 | 28 |  |  |  | b:1 c:27 | `unaos/arroyo:43` |
| bash | 24 | 24 |  |  |  | b:20 c:4 | `unaos/arroyo:1` |
| sort | 23 | 23 |  |  |  | b:2 c:21 | `unaos/arroyo:8615` |
| tr | 23 | 23 |  |  |  | b:7 c:16 | `unaos/arroyo:8615` |
| git | 21 | 18 | 2 |  | 1 | b:1 c:20 | `unaos/arroyo:113` |
| sed | 21 | 17 |  |  | 4 | b:2 c:19 | `unaos/arroyo:9000` |
| cargo | 15 | 15 |  |  |  | a | `unaos/arroyo:6444` |
| cut | 12 | 11 | 1 |  |  | b:1 c:11 | `unaos/arroyo:116` |
| mkdir | 12 | 8 |  | 1 | 3 | b:6 c:6 | `unaos/arroyo:2936` |
| wc | 11 | 11 |  |  |  | b:1 c:10 | `unaos/arroyo:11763` |
| comm | 10 | 10 |  |  |  | c | `unaos/scripts/fixture-reachable.sh:130` |
| cat | 9 | 9 |  |  |  | b:2 c:7 | `unaos/arroyo:8881` |
| cp | 7 | 2 |  |  | 5 | c | `unaos/arroyo:15097` |
| head | 6 | 6 |  |  |  | b:2 c:4 | `unaos/arroyo:9077` |
| mktemp | 6 | 5 |  |  | 1 | c | `unaos/arroyo:15088` |
| od | 6 | 6 |  |  |  | b:2 c:4 | `unaos/arroyo:9077` |
| rm | 6 | 1 |  | 1 | 4 | b:1 c:5 | `unaos/arroyo:2936` |
| basename | 5 | 5 |  |  |  | b:1 c:4 | `unaos/arroyo:9000` |
| rustc | 5 | 5 |  |  |  | a | `unaos/arroyo:9085` |
| find | 4 | 4 |  |  |  | b:1 c:3 | `unaos/arroyo:9123` |
| date | 2 | 2 |  |  |  | b | `unaos/arroyo:8775` |
| tar | 2 |  |  |  | 2 | c | `unaos/arroyo:15092` |
| cc (linker) | 1 | 1 |  |  |  | a | `rust-toolchain.toml:1` |
| cksum | 1 | 1 |  |  |  | b | `unaos/arroyo:8766` |
| diff | 1 | 1 |  |  |  | c | `unaos/scripts/arch-families.sh:77` |
| llvm-objcopy | 1 | 1 |  |  |  | b | `unaos/arroyo:11749` |
| mv | 1 | 1 |  |  |  | b | `unaos/arroyo:11762` |
| paste | 1 | 1 |  |  |  | c | `unaos/scripts/check-roots.sh:148` |
| rust-lld | 1 | 1 |  |  |  | a | `unaos/x86_64-unaos.json:9` |
| sha256sum | 1 |  | 1 |  |  | c | `unaos/arroyo:116` |
| shasum | 1 |  | 1 |  |  | c | `unaos/arroyo:116` |
| xargs | 1 | 1 |  |  |  | c | `unaos/scripts/fixture-reachable.sh:107` |

### gates

| program | sites | every run | git tree | knob | other host | mark | first site |
|---|---:|---:|---:|---:|---:|---|---|
| grep | 64 | 63 |  |  | 1 | c | `unaos/arroyo:15100` |
| awk | 34 | 34 |  |  |  | c | `unaos/arroyo:15007` |
| python3 | 19 | 19 |  |  |  | c | `unaos/arroyo:15028` |
| dirname | 14 | 14 |  |  |  | c | `unaos/arroyo:43` |
| sed | 14 | 10 |  |  | 4 | c | `unaos/arroyo:15031` |
| tr | 14 | 14 |  |  |  | c | `unaos/scripts/banner-cert.sh:479` |
| sort | 12 | 12 |  |  |  | c | `unaos/scripts/charter-check.sh:103` |
| cut | 11 | 10 | 1 |  |  | c | `unaos/arroyo:116` |
| bash | 10 | 10 |  |  |  | c | `unaos/arroyo:1` |
| wc | 9 | 9 |  |  |  | c | `unaos/scripts/banner-cert.sh:479` |
| comm | 8 | 8 |  |  |  | c | `unaos/scripts/knob-hygiene.sh:45` |
| git | 8 | 5 | 2 |  | 1 | c | `unaos/arroyo:113` |
| cp | 7 | 2 |  |  | 5 | c | `unaos/arroyo:15097` |
| mkdir | 7 | 3 |  | 1 | 3 | c | `unaos/arroyo:2936` |
| mktemp | 5 | 4 |  |  | 1 | c | `unaos/arroyo:15088` |
| rm | 5 |  |  | 1 | 4 | c | `unaos/arroyo:2936` |
| cat | 4 | 4 |  |  |  | c | `unaos/scripts/banner-cert.sh:313` |
| head | 4 | 4 |  |  |  | c | `unaos/scripts/knob-hygiene.sh:54` |
| od | 4 | 4 |  |  |  | c | `unaos/scripts/banner-cert.sh:495` |
| basename | 3 | 3 |  |  |  | c | `unaos/scripts/charter-check.sh:29` |
| find | 2 | 2 |  |  |  | c | `unaos/scripts/charter-check.sh:103` |
| tar | 2 |  |  |  | 2 | c | `unaos/arroyo:15092` |
| sha256sum | 1 |  | 1 |  |  | c | `unaos/arroyo:116` |
| shasum | 1 |  | 1 |  |  | c | `unaos/arroyo:116` |

### host-tests

| program | sites | every run | git tree | knob | other host | mark | first site |
|---|---:|---:|---:|---:|---:|---|---|
| a program of the tree | 35 |  |  |  | 35 | c | `handlers/aether/tests/conform_letters.rs:297` |
| git | 32 | 3 | 2 |  | 27 | c | `unaos/arroyo:113` |
| python3 | 28 | 1 |  |  | 27 | c | `unaos/arroyo:15315` |
| (named by a variable) | 27 |  |  |  | 27 | c | `handlers/amber_bytes/src/disks.rs:155` |
| sh | 19 |  |  |  | 19 | c | `handlers/facet/tests/oracles.rs:184` |
| curl | 16 |  |  |  | 16 | c | `handlers/aether/tests/style_time.rs:43` |
| node | 14 |  |  |  | 14 | c | `handlers/aether/tests/text_oracle.rs:249` |
| openssl | 14 |  |  |  | 14 | c | `unaos/libs/net/http_core/tests/aia_e2e.rs:74` |
| sha256sum | 14 |  | 1 |  | 13 | c | `unaos/arroyo:116` |
| fc-match | 5 |  |  |  | 5 | c | `libs/text_host/src/db.rs:998` |
| bash | 4 | 1 |  |  | 3 | c | `unaos/arroyo:1` |
| umount | 4 |  |  |  | 4 | c | `handlers/matrix/src/carry.rs:829` |
| Xvfb | 3 |  |  |  | 3 | c | `libs/quartzite/tests/surface_gtk.rs:27` |
| kill | 3 |  |  |  | 3 | c | `tools/aethervideo-check/tests/oracle.rs:58` |
| mount | 3 |  |  |  | 3 | c | `handlers/matrix/src/carry.rs:807` |
| fc-list | 2 |  |  |  | 2 | c | `unaos/libs/test_fetch.rs:56` |
| rustc | 2 | 1 |  |  | 1 | a | `rust-toolchain.toml:1` |
| cargo | 1 | 1 |  |  |  | a | `unaos/scripts/test-count.py:148` |
| cc (linker) | 1 | 1 |  |  |  | a | `rust-toolchain.toml:1` |
| cut | 1 |  | 1 |  |  | c | `unaos/arroyo:116` |
| dirname | 1 | 1 |  |  |  | c | `unaos/arroyo:43` |
| gcloud | 1 |  |  |  | 1 | c | `libs/gneiss_pal/src/api/gemini.rs:118` |
| grep | 1 |  |  |  | 1 | c | `handlers/matrix/src/carry.rs:759` |
| headless_shell | 1 |  |  |  | 1 | c | `handlers/aether/tests/script_oracle.rs:77` |
| mcopy | 1 |  |  |  | 1 | c | `tools/una-card/src/main.rs:95` |
| mkdir | 1 |  |  | 1 |  | c | `unaos/arroyo:2936` |
| mkfifo | 1 |  |  |  | 1 | c | `handlers/matrix/tests/open.rs:148` |
| mkfs.vfat | 1 |  |  |  | 1 | c | `tools/una-card/src/main.rs:90` |
| npm | 1 |  |  |  | 1 | c | `unaos/libs/web/html_core/tests/m3_oracle.rs:144` |
| rm | 1 |  |  | 1 |  | c | `unaos/arroyo:2936` |
| shasum | 1 |  | 1 |  |  | c | `unaos/arroyo:116` |
| stty | 1 |  |  |  | 1 | c | `tools/holocron/src/main.rs:82` |
| tar | 1 |  |  |  | 1 | c | `unaos/libs/ml/infer_core/tests/common/mod.rs:64` |
| unzip | 1 |  |  |  | 1 | c | `unaos/libs/media/h264_core/tests/common/mod.rs:162` |

### test

| program | sites | every run | git tree | knob | fetch | fixture | other host | mark | first site |
|---|---:|---:|---:|---:|---:|---:|---:|---|---|
| rm | 50 | 10 |  | 1 |  | 39 |  | c | `unaos/arroyo:2936` |
| rustc | 50 | 39 |  |  |  | 11 |  | c | `unaos/arroyo:3541` |
| awk | 45 | 36 |  | 5 |  | 4 |  | c | `unaos/arroyo:3541` |
| tr | 43 | 39 |  |  |  | 4 |  | c | `unaos/arroyo:3671` |
| mkdir | 37 | 23 |  | 1 |  | 13 |  | c | `unaos/arroyo:2936` |
| cp | 34 | 11 |  |  |  | 23 |  | c | `unaos/arroyo:3997` |
| od | 26 | 22 |  |  |  | 4 |  | c | `unaos/arroyo:3786` |
| cargo | 24 | 21 |  |  |  | 3 |  | c | `unaos/arroyo:3750` |
| grep | 21 | 4 |  |  |  | 17 |  | c | `unaos/arroyo:3665` |
| wc | 19 | 18 |  |  |  | 1 |  | c | `unaos/arroyo:3665` |
| python3 | 18 | 13 |  | 3 |  | 1 | 1 | c | `unaos/arroyo:3813` |
| llvm-objcopy | 16 | 15 |  |  |  | 1 |  | c | `unaos/arroyo:3778` |
| head | 12 | 12 |  |  |  |  |  | c | `unaos/arroyo:3786` |
| its own fixture | 12 |  |  |  |  | 12 |  | c | `unaos/arroyo:4000` |
| sha256sum | 10 | 2 | 1 |  |  | 7 |  | c | `unaos/arroyo:116` |
| git | 8 | 1 | 2 |  |  | 5 |  | c | `unaos/arroyo:113` |
| make | 7 |  |  |  |  | 7 |  | c | `unaos/arroyo:4020` |
| diskutil | 6 |  |  |  |  |  | 6 | c | `unaos/scripts/make-fat-img.sh:267` |
| sed | 6 | 1 |  |  |  | 5 |  | c | `unaos/arroyo:3563` |
| basename | 5 | 2 |  |  |  | 3 |  | c | `unaos/arroyo:4258` |
| ld.lld | 5 |  |  |  |  | 5 |  | c | `unaos/libs/sys/ldso_core/fixtures/dyn/build.sh:10` |
| ldrun | 5 |  |  |  |  | 5 |  | c | `unaos/arroyo:4307` |
| cat | 4 | 2 |  | 2 |  |  |  | c | `unaos/arroyo:6238` |
| clang | 4 |  |  |  |  | 4 |  | c | `unaos/libs/sys/ldso_core/fixtures/dyn/build.sh:11` |
| curl | 4 |  |  |  | 1 | 3 |  | c | `unaos/arroyo:4166` |
| cut | 4 | 1 | 1 |  |  | 2 |  | c | `unaos/arroyo:116` |
| strip | 4 |  |  |  |  | 4 |  | c | `unaos/arroyo:4178` |
| bash | 3 | 3 |  |  |  |  |  | c | `unaos/arroyo:1` |
| dirname | 3 | 2 |  |  |  | 1 |  | c | `unaos/arroyo:43` |
| hdiutil | 3 |  |  |  |  |  | 3 | c | `unaos/scripts/make-fat-img.sh:268` |
| llvm-nm | 3 | 3 |  |  |  |  |  | c | `unaos/arroyo:3550` |
| tar | 3 |  |  |  |  | 3 |  | c | `unaos/arroyo:4168` |
| uname | 3 | 2 |  |  |  | 1 |  | c | `unaos/arroyo:15212` |
| configure (sh) | 2 |  |  |  |  | 2 |  | c | `unaos/arroyo:4020` |
| date | 2 | 2 |  |  |  |  |  | c | `unaos/arroyo:6164` |
| dd | 2 | 2 |  |  |  |  |  | c | `unaos/scripts/make-fat-img.sh:386` |
| du | 2 |  |  |  |  | 2 |  | c | `unaos/arroyo:4258` |
| gcc | 2 |  |  |  |  | 2 |  | c | `unaos/arroyo:15235` |
| ls | 2 |  |  |  |  | 2 |  | c | `unaos/arroyo:4258` |
| readelf | 2 |  |  |  |  | 2 |  | c | `unaos/arroyo:4156` |
| rustup | 2 |  |  |  |  | 2 |  | c | `unaos/arroyo:4106` |
| shasum | 2 | 1 | 1 |  |  |  |  | c | `unaos/arroyo:116` |
| stat | 2 | 1 |  |  |  |  | 1 | c | `unaos/arroyo:15166` |
| sync | 2 | 2 |  |  |  |  |  | c | `unaos/scripts/make-fat-img.sh:318` |
| truncate | 2 | 2 |  |  |  |  |  | c | `unaos/scripts/make-fat-img.sh:370` |
| LLD.LNX or rust-lld | 1 |  |  |  |  | 1 |  | c | `unaos/arroyo:4256` |
| ar | 1 |  |  |  |  | 1 |  | c | `unaos/arroyo:4238` |
| cc (linker) | 1 | 1 |  |  |  |  |  | c | `rust-toolchain.toml:1` |
| chmod | 1 |  |  |  |  | 1 |  | c | `unaos/arroyo:4197` |
| cmake | 1 |  |  |  |  | 1 |  | c | `unaos/arroyo:4171` |
| find | 1 | 1 |  |  |  |  |  | c | `unaos/scripts/make-fat-img.sh:319` |
| llvm-objdump | 1 | 1 |  |  |  |  |  | c | `unaos/scripts/elf-entry-check.sh:37` |
| ln | 1 |  |  |  |  | 1 |  | c | `unaos/libs/sys/ldso_core/fixtures/dyn/build.sh:15` |
| lsof | 1 |  |  | 1 |  |  |  | c | `unaos/arroyo:5961` |
| mcopy | 1 | 1 |  |  |  |  |  | c | `unaos/scripts/make-fat-img.sh:380` |
| mkfile | 1 | 1 |  |  |  |  |  | c | `unaos/scripts/make-fat-img.sh:277` |
| mkfs.vfat | 1 | 1 |  |  |  |  |  | c | `unaos/scripts/make-fat-img.sh:371` |
| mktemp | 1 | 1 |  |  |  |  |  | c | `unaos/scripts/make-fat-img.sh:405` |
| mv | 1 | 1 |  |  |  |  |  | c | `unaos/scripts/make-fat-img.sh:76` |
| newfs_msdos | 1 | 1 |  |  |  |  |  | c | `unaos/scripts/make-fat-img.sh:295` |
| ninja | 1 |  |  |  |  | 1 |  | c | `unaos/arroyo:4177` |
| nproc | 1 |  |  |  |  | 1 |  | c | `unaos/arroyo:15167` |
| qemu-system-x86_64 | 1 | 1 |  |  |  |  |  | c | `unaos/builder/src/main.rs:2011` |
| rust-lld | 1 | 1 |  |  |  |  |  | c | `unaos/x86_64-unaos.json:9` |
| sfdisk | 1 | 1 |  |  |  |  |  | c | `unaos/scripts/make-fat-img.sh:396` |
| sh | 1 |  |  |  |  | 1 |  | c | `unaos/arroyo:4306` |
| sort | 1 | 1 |  |  |  |  |  | c | `unaos/arroyo:3560` |
| sudo | 1 |  |  |  |  |  | 1 | c | `unaos/builder/src/main.rs:2007` |
| sysctl | 1 |  |  |  |  | 1 |  | c | `unaos/arroyo:15167` |
| yes | 1 |  |  |  |  | 1 |  | c | `unaos/arroyo:4073` |

### esp-arm

| program | sites | every run | git tree | knob | mark | first site |
|---|---:|---:|---:|---:|---|---|
| awk | 13 | 13 |  |  | b | `unaos/arroyo:3710` |
| tr | 10 | 9 | 1 |  | b | `unaos/arroyo:3671` |
| wc | 9 | 8 | 1 |  | b | `unaos/arroyo:3665` |
| git | 8 | 1 | 7 |  | b | `unaos/arroyo:113` |
| rustc | 7 | 7 |  |  | a | `unaos/arroyo:3739` |
| od | 5 | 5 |  |  | b | `unaos/arroyo:11757` |
| grep | 4 | 4 |  |  | b | `unaos/arroyo:3665` |
| cargo | 3 | 3 |  |  | a | `unaos/arroyo:4849` |
| cat | 3 | 3 |  |  | b | `unaos/scripts/banner-cert.sh:313` |
| cp | 3 | 3 |  |  | b | `unaos/arroyo:4907` |
| cut | 3 | 2 | 1 |  | b | `unaos/arroyo:116` |
| dirname | 3 | 3 |  |  | b | `unaos/arroyo:43` |
| mkdir | 3 | 2 |  | 1 | b | `unaos/arroyo:2936` |
| rm | 3 | 1 | 1 | 1 | b | `unaos/arroyo:2936` |
| bash | 2 | 2 |  |  | b | `unaos/arroyo:1` |
| dd | 2 | 2 |  |  | b | `unaos/arroyo:4933` |
| sha256sum | 2 | 1 | 1 |  | b | `unaos/arroyo:116` |
| shasum | 2 | 1 | 1 |  | b | `unaos/arroyo:116` |
| cc (linker) | 1 | 1 |  |  | a | `rust-toolchain.toml:1` |
| gzip | 1 |  | 1 |  | b | `unaos/arroyo:9829` |
| head | 1 | 1 |  |  | b | `unaos/arroyo:11757` |
| llvm-nm | 1 | 1 |  |  | b | `unaos/arroyo:3739` |
| llvm-objcopy | 1 | 1 |  |  | b | `unaos/arroyo:11749` |
| mv | 1 | 1 |  |  | b | `unaos/arroyo:11762` |
| rust-lld | 1 | 1 |  |  | a | `unaos/aarch64-unaos.json:8` |

### esp-jetson

| program | sites | every run | git tree | knob | other host | mark | first site |
|---|---:|---:|---:|---:|---:|---|---|
| tr | 30 | 25 | 1 | 4 |  | b | `unaos/arroyo:3671` |
| awk | 23 | 19 |  | 2 | 2 | b:21 c:2 | `unaos/arroyo:3710` |
| od | 18 | 14 |  | 4 |  | b | `unaos/arroyo:4621` |
| wc | 17 | 15 | 1 | 1 |  | b | `unaos/arroyo:3665` |
| rustc | 15 | 11 |  | 4 |  | a | `unaos/arroyo:3739` |
| cargo | 14 | 11 |  | 3 |  | a | `unaos/arroyo:4450` |
| cp | 14 | 4 |  | 9 | 1 | b:13 c:1 | `unaos/arroyo:4907` |
| git | 13 | 6 | 7 |  |  | b | `unaos/arroyo:113` |
| mkdir | 13 | 6 |  | 7 |  | b | `unaos/arroyo:2936` |
| dd | 12 | 11 |  |  | 1 | b:11 c:1 | `unaos/arroyo:4933` |
| rm | 12 | 10 | 1 | 1 |  | b | `unaos/arroyo:2936` |
| cut | 9 | 8 | 1 |  |  | b | `unaos/arroyo:116` |
| hdiutil | 8 |  |  |  | 8 | c | `unaos/scripts/make-pi-img.sh:74` |
| head | 8 | 6 |  | 2 |  | b | `unaos/arroyo:4621` |
| llvm-objcopy | 8 | 6 |  | 2 |  | b | `unaos/arroyo:4616` |
| cat | 6 | 6 |  |  |  | b | `unaos/arroyo:11126` |
| dirname | 6 | 6 |  |  |  | b | `unaos/arroyo:43` |
| bash | 4 | 4 |  |  |  | b | `unaos/arroyo:1` |
| du | 4 | 4 |  |  |  | b | `unaos/arroyo:11402` |
| grep | 4 | 4 |  |  |  | b | `unaos/arroyo:3665` |
| stat | 4 | 2 |  |  | 2 | b:2 c:2 | `unaos/scripts/make-pi-img.sh:50` |
| basename | 3 | 3 |  |  |  | b | `unaos/arroyo:11010` |
| mcopy | 3 | 3 |  |  |  | b | `unaos/scripts/make-pi-img.sh:328` |
| python3 | 3 | 1 |  | 2 |  | b | `unaos/arroyo:4624` |
| sha256sum | 3 | 2 | 1 |  |  | b | `unaos/arroyo:116` |
| shasum | 3 | 2 | 1 |  |  | b | `unaos/arroyo:116` |
| diskutil | 2 |  |  |  | 2 | c | `unaos/scripts/make-pi-img.sh:273` |
| gzip | 2 | 1 | 1 |  |  | b | `unaos/arroyo:9829` |
| llvm-nm | 2 | 1 |  | 1 |  | b | `unaos/arroyo:3739` |
| mktemp | 2 | 1 |  |  | 1 | b:1 c:1 | `unaos/scripts/make-pi-img.sh:200` |
| rmdir | 2 | 1 |  |  | 1 | b:1 c:1 | `unaos/scripts/make-pi-img.sh:75` |
| tar | 2 | 2 |  |  |  | b | `unaos/scripts/make-pi-img.sh:211` |
| cc (linker) | 1 | 1 |  |  |  | a | `rust-toolchain.toml:1` |
| date | 1 | 1 |  |  |  | b | `unaos/scripts/make-pi-img.sh:102` |
| ditto | 1 |  |  |  | 1 | c | `unaos/scripts/make-pi-img.sh:287` |
| dot_clean | 1 |  |  |  | 1 | c | `unaos/scripts/make-pi-img.sh:294` |
| find | 1 | 1 |  |  |  | b | `unaos/scripts/make-pi-img.sh:215` |
| mkfs.fat | 1 | 1 |  |  |  | b | `unaos/scripts/make-pi-img.sh:327` |
| mv | 1 | 1 |  |  |  | b | `unaos/arroyo:11762` |
| rust-lld | 1 | 1 |  |  |  | a | `unaos/aarch64-unaos.json:8` |
| sed | 1 | 1 |  |  |  | b | `unaos/scripts/make-pi-img.sh:217` |
| sleep | 1 | 1 |  |  |  | b | `unaos/scripts/make-pi-img.sh:121` |
| sort | 1 | 1 |  |  |  | b | `unaos/scripts/make-pi-img.sh:217` |
| uname | 1 | 1 |  |  |  | b | `unaos/scripts/make-pi-img.sh:49` |

### kernel8

| program | sites | every run | git tree | knob | fetch | other host | mark | first site |
|---|---:|---:|---:|---:|---:|---:|---|---|
| tr | 34 | 30 |  | 4 |  |  | b | `unaos/arroyo:4621` |
| cp | 24 | 15 |  | 8 |  | 1 | b:23 c:1 | `unaos/arroyo:10867` |
| od | 20 | 16 |  | 4 |  |  | b | `unaos/arroyo:4621` |
| awk | 17 | 13 |  | 2 |  | 2 | b:15 c:2 | `unaos/arroyo:4609` |
| mkdir | 16 | 9 |  | 7 |  |  | b | `unaos/arroyo:2936` |
| cargo | 14 | 11 |  | 3 |  |  | a | `unaos/arroyo:4450` |
| rm | 14 | 13 |  | 1 |  |  | b | `unaos/arroyo:2936` |
| wc | 13 | 12 |  | 1 |  |  | b | `unaos/arroyo:4669` |
| head | 12 | 10 |  | 2 |  |  | b | `unaos/arroyo:4621` |
| llvm-objcopy | 11 | 9 |  | 2 |  |  | b | `unaos/arroyo:4616` |
| rustc | 11 | 7 |  | 4 |  |  | a | `unaos/arroyo:4609` |
| dd | 10 | 9 |  |  |  | 1 | b:9 c:1 | `unaos/scripts/fat-clusters.sh:16` |
| git | 8 | 6 | 2 |  |  |  | b | `unaos/arroyo:113` |
| hdiutil | 8 |  |  |  |  | 8 | c | `unaos/scripts/make-pi-img.sh:74` |
| cut | 7 | 6 | 1 |  |  |  | b | `unaos/arroyo:116` |
| dirname | 6 | 6 |  |  |  |  | b | `unaos/arroyo:43` |
| stat | 6 | 3 |  |  |  | 3 | b:3 c:3 | `unaos/arroyo:11596` |
| cat | 5 | 5 |  |  |  |  | b | `unaos/arroyo:11593` |
| bash | 4 | 4 |  |  |  |  | b | `unaos/arroyo:1` |
| du | 3 | 3 |  |  |  |  | b | `unaos/scripts/make-pi-img.sh:239` |
| mcopy | 3 | 3 |  |  |  |  | b | `unaos/scripts/make-pi-img.sh:328` |
| python3 | 3 | 1 |  | 2 |  |  | b | `unaos/arroyo:4624` |
| date | 2 | 2 |  |  |  |  | b | `unaos/arroyo:11597` |
| diskutil | 2 |  |  |  |  | 2 | c | `unaos/scripts/make-pi-img.sh:273` |
| mktemp | 2 | 1 |  |  |  | 1 | b:1 c:1 | `unaos/scripts/make-pi-img.sh:200` |
| rmdir | 2 | 1 |  |  |  | 1 | b:1 c:1 | `unaos/scripts/make-pi-img.sh:75` |
| sha256sum | 2 | 1 | 1 |  |  |  | b | `unaos/arroyo:116` |
| shasum | 2 | 1 | 1 |  |  |  | b | `unaos/arroyo:116` |
| sleep | 2 | 2 |  |  |  |  | b | `unaos/arroyo:11613` |
| tar | 2 | 2 |  |  |  |  | b | `unaos/scripts/make-pi-img.sh:211` |
| basename | 1 | 1 |  |  |  |  | b | `unaos/scripts/make-pi-img.sh:67` |
| cc (linker) | 1 | 1 |  |  |  |  | a | `rust-toolchain.toml:1` |
| curl | 1 |  |  |  | 1 |  | c | `unaos/arroyo:12956` |
| ditto | 1 |  |  |  |  | 1 | c | `unaos/scripts/make-pi-img.sh:287` |
| dot_clean | 1 |  |  |  |  | 1 | c | `unaos/scripts/make-pi-img.sh:294` |
| find | 1 | 1 |  |  |  |  | b | `unaos/scripts/make-pi-img.sh:215` |
| grep | 1 | 1 |  |  |  |  | b | `unaos/scripts/banner-cert.sh:479` |
| gzip | 1 | 1 |  |  |  |  | b | `unaos/scripts/make-pi-img.sh:227` |
| llvm-nm | 1 |  |  | 1 |  |  | b | `unaos/arroyo:4669` |
| mkfs.fat | 1 | 1 |  |  |  |  | b | `unaos/scripts/make-pi-img.sh:327` |
| mv | 1 | 1 |  |  |  |  | b | `unaos/arroyo:11762` |
| rust-lld | 1 | 1 |  |  |  |  | a | `unaos/aarch64-unaos.json:8` |
| sed | 1 | 1 |  |  |  |  | b | `unaos/scripts/make-pi-img.sh:217` |
| sort | 1 | 1 |  |  |  |  | b | `unaos/scripts/make-pi-img.sh:217` |
| uname | 1 | 1 |  |  |  |  | b | `unaos/scripts/make-pi-img.sh:49` |

## 8. All verbs together, by number of call sites

A site that several verbs reach is counted once in the second column.

| program | sites in the source | esp-x86 | check | gates | host-tests | test | esp-arm | esp-jetson | kernel8 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| awk | 117 | 39 | 53 | 34 |  | 45 | 13 | 23 | 17 |
| grep | 115 | 18 | 93 | 64 | 1 | 21 | 4 | 4 | 1 |
| tr | 99 | 41 | 23 | 14 |  | 43 | 10 | 30 | 34 |
| cp | 81 | 28 | 7 | 7 |  | 34 | 3 | 14 | 24 |
| python3 | 80 | 4 | 30 | 19 | 28 | 18 |  | 3 | 3 |
| rm | 78 | 49 | 6 | 5 | 1 | 50 | 3 | 12 | 14 |
| mkdir | 70 | 36 | 12 | 7 | 1 | 37 | 3 | 13 | 16 |
| rustc | 68 | 51 | 5 |  | 2 | 50 | 7 | 15 | 11 |
| cargo | 65 | 32 | 15 |  | 1 | 24 | 3 | 14 | 14 |
| git | 65 | 13 | 21 | 8 | 32 | 8 | 8 | 13 | 8 |
| od | 47 | 30 | 6 | 4 |  | 26 | 5 | 18 | 20 |
| wc | 44 | 13 | 11 | 9 |  | 19 | 9 | 17 | 13 |
| a program of the tree | 35 |  |  |  | 35 |  |  |  |  |
| bash | 35 | 3 | 24 | 10 | 4 | 3 | 2 | 4 | 4 |
| dirname | 33 | 4 | 28 | 14 | 1 | 3 | 3 | 6 | 6 |
| head | 30 | 9 | 6 | 4 |  | 12 | 1 | 8 | 12 |
| sed | 28 | 6 | 21 | 14 |  | 6 |  | 1 | 1 |
| (named by a variable) | 27 |  |  |  | 27 |  |  |  |  |
| llvm-objcopy | 27 | 16 | 1 |  |  | 16 | 1 | 8 | 11 |
| sort | 25 | 1 | 23 | 12 |  | 1 |  | 1 | 1 |
| sha256sum | 24 | 9 | 1 | 1 | 14 | 10 | 2 | 3 | 2 |
| cut | 23 | 7 | 12 | 11 | 1 | 4 | 3 | 9 | 7 |
| curl | 22 | 5 |  |  | 16 | 4 |  |  | 1 |
| sh | 20 | 1 |  |  | 19 | 1 |  |  |  |
| cat | 17 | 3 | 9 | 4 |  | 4 | 3 | 6 | 5 |
| dd | 14 |  |  |  |  | 2 | 2 | 12 | 10 |
| node | 14 |  |  |  | 14 |  |  |  |  |
| openssl | 14 |  |  |  | 14 |  |  |  |  |
| basename | 13 | 5 | 5 | 3 |  | 5 |  | 3 | 1 |
| its own fixture | 12 | 12 |  |  |  | 12 |  |  |  |
| hdiutil | 11 |  |  |  |  | 3 |  | 8 | 8 |
| comm | 10 |  | 10 | 8 |  |  |  |  |  |
| mktemp | 9 |  | 6 | 5 |  | 1 |  | 2 | 2 |
| tar | 9 | 4 | 2 | 2 | 1 | 3 |  | 2 | 2 |
| diskutil | 8 |  |  |  |  | 6 |  | 2 | 2 |
| find | 8 | 2 | 4 | 2 |  | 1 |  | 1 | 1 |
| stat | 8 | 2 |  |  |  | 2 |  | 4 | 6 |
| du | 7 | 3 |  |  |  | 2 |  | 4 | 3 |
| make | 7 | 7 |  |  |  | 7 |  |  |  |
| date | 6 |  | 2 |  |  | 2 |  | 1 | 2 |
| fc-match | 5 |  |  |  | 5 |  |  |  |  |
| ld.lld | 5 | 5 |  |  |  | 5 |  |  |  |
| ldrun | 5 | 5 |  |  |  | 5 |  |  |  |
| mcopy | 5 | 1 |  |  | 1 | 1 |  | 3 | 3 |
| clang | 4 | 4 |  |  |  | 4 |  |  |  |
| llvm-nm | 4 | 3 |  |  |  | 3 | 1 | 2 | 1 |
| shasum | 4 | 3 | 1 | 1 | 1 | 2 | 2 | 3 | 2 |
| strip | 4 | 4 |  |  |  | 4 |  |  |  |
| umount | 4 |  |  |  | 4 |  |  |  |  |
| uname | 4 | 1 |  |  |  | 3 |  | 1 | 1 |
| Xvfb | 3 |  |  |  | 3 |  |  |  |  |
| kill | 3 |  |  |  | 3 |  |  |  |  |
| mount | 3 |  |  |  | 3 |  |  |  |  |
| ar | 2 | 2 |  |  |  | 1 |  |  |  |
| configure (sh) | 2 | 2 |  |  |  | 2 |  |  |  |
| fc-list | 2 |  |  |  | 2 |  |  |  |  |
| gcc | 2 | 2 |  |  |  | 2 |  |  |  |
| gzip | 2 | 1 |  |  |  |  | 1 | 2 | 1 |
| ls | 2 | 2 |  |  |  | 2 |  |  |  |
| mkfs.vfat | 2 | 1 |  |  | 1 | 1 |  |  |  |
| mv | 2 |  | 1 |  |  | 1 | 1 | 1 | 1 |
| readelf | 2 | 2 |  |  |  | 2 |  |  |  |
| rmdir | 2 |  |  |  |  |  |  | 2 | 2 |
| rust-lld | 2 | 1 | 1 |  |  | 1 | 1 | 1 | 1 |
| rustup | 2 | 2 |  |  |  | 2 |  |  |  |
| sleep | 2 |  |  |  |  |  |  | 1 | 2 |
| sync | 2 |  |  |  |  | 2 |  |  |  |
| truncate | 2 |  |  |  |  | 2 |  |  |  |
| LLD.LNX or rust-lld | 1 | 1 |  |  |  | 1 |  |  |  |
| apt-get | 1 | 1 |  |  |  |  |  |  |  |
| cc (linker) | 1 | 1 | 1 |  | 1 | 1 | 1 | 1 | 1 |
| chmod | 1 | 1 |  |  |  | 1 |  |  |  |
| cksum | 1 |  | 1 |  |  |  |  |  |  |
| cmake | 1 | 1 |  |  |  | 1 |  |  |  |
| diff | 1 |  | 1 |  |  |  |  |  |  |
| ditto | 1 |  |  |  |  |  |  | 1 | 1 |
| dot_clean | 1 |  |  |  |  |  |  | 1 | 1 |
| dpkg-deb | 1 | 1 |  |  |  |  |  |  |  |
| gcloud | 1 |  |  |  | 1 |  |  |  |  |
| headless_shell | 1 |  |  |  | 1 |  |  |  |  |
| id | 1 | 1 |  |  |  |  |  |  |  |
| llvm-objdump | 1 | 1 |  |  |  | 1 |  |  |  |
| ln | 1 | 1 |  |  |  | 1 |  |  |  |
| lsof | 1 |  |  |  |  | 1 |  |  |  |
| mkfifo | 1 |  |  |  | 1 |  |  |  |  |
| mkfile | 1 |  |  |  |  | 1 |  |  |  |
| mkfs.fat | 1 |  |  |  |  |  |  | 1 | 1 |
| newfs_msdos | 1 |  |  |  |  | 1 |  |  |  |
| ninja | 1 | 1 |  |  |  | 1 |  |  |  |
| npm | 1 |  |  |  | 1 |  |  |  |  |
| nproc | 1 | 1 |  |  |  | 1 |  |  |  |
| paste | 1 |  | 1 |  |  |  |  |  |  |
| qemu-system-x86_64 | 1 |  |  |  |  | 1 |  |  |  |
| sfdisk | 1 |  |  |  |  | 1 |  |  |  |
| sha512sum | 1 | 1 |  |  |  |  |  |  |  |
| stty | 1 |  |  |  | 1 |  |  |  |  |
| sudo | 1 |  |  |  |  | 1 |  |  |  |
| sysctl | 1 | 1 |  |  |  | 1 |  |  |  |
| tail | 1 | 1 |  |  |  |  |  |  |  |
| unzip | 1 |  |  |  | 1 |  |  |  |  |
| xargs | 1 |  | 1 |  |  |  |  |  |  |
| yes | 1 | 1 |  |  |  | 1 |  |  |  |
