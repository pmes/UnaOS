# Review of 6998fa191..1cc41f1c5 (exec-heapsize round 2; whole branch 75e278347..1cc41f1c5)

Everything here is by reading, by sha. Nothing was built or run by me. I also read the builder's logs in `exec/scratch/heapsize/` and old Pi 4 captures in `unaos-bench/capture/`. Paths are relative to `unaos/crates/kernel/src/` unless they start with `unaos/` or `docs/`. Findings go on from H11.

## Verdict

| Question | Answer |
|---|---|
| May 1cc41f1c5 be pushed? | **Yes.** |
| May it be merged into the tree that boots real machines, knob off? | **Yes.** With the knob off no road leads to a heap over 48 MiB. H12 and H13 are about an image that carries the knob; fix them soon after. |
| May the probe build go on a card for the owner's one boot? | **Not yet.** By reading it is safe for the board: it writes only to free RAM. But as it stands it would measure about one minute of a nearly idle desktop and call that a full answer (H14). Fix H14, and the `metal.md` lines in H13, H15 and H16, first. All are small. |

## Findings

### H12. MEDIUM. An image that carries the knob now grows on a real Pi 4 with its DTB; round 1 held it
`frames.rs:793`: `grows = heapgrow && !heapprobe && (dtb.1 > 0 || dtb.0 < HEAP_LO)`.
- Round 1 needed "figure from the mailbox, and no DTB". This round replaced that test with the knob. It did not add the knob to it.
- **Case.** A `kernel8-test` image reaches a card (H13). The real board passes a DTB, so `dtb.1 > 0`, and the heap becomes 256 MiB. With round 1's test kept as well, that board would stay at 48 MiB.
- QEMU needs only the mailbox case: x0 is 0x100 and there is no DTB (`probe2.serial`).
- **Fix.** `cfg!(feature = "heapgrow") && !cfg!(feature = "heapprobe") && s.src == Source::Mailbox && dtb.1 == 0 && dtb.0 < HEAP_LO`. Then a wrong card grows only if it also has no DTB.

### H13. MEDIUM. The test image and the card image are the same file, and nothing checks the file before it is staged
`kernel8-test`, `kernel8-run` and `kernel8` all write `target/UnaOS-pi4-baremetal.img` (`unaos/arroyo:13414`). The refusal (`unaos/arroyo:213-218`) looks at the verb, not at the image.
- **Case.** `kernel8-test` ran earlier in the tree. Then `./arroyo kernel8` stops early, for example on a failed firmware fetch. The next line of `metal.md` section 1, `cp target/UnaOS-pi4-baremetal.img`, copies the old test image. `stage-pi4.sh` and `flash-pi4.sh` do not look inside it.
- `metal.md` asks for `heapprobe` in the build's printed banner. That speaks for the build, not for the file.
- `docs/dev/STRUCTURAL_GATES.md` admits the gate cannot stop this.
- **Fix now, in `metal.md`,** after the `cp`:

      LC_ALL=C grep -a -c -F '[heapprobe] mailbox' "$IMG"       # must not be 0
      LC_ALL=C grep -a -c -F '[heap] heapgrow image' "$IMG"     # must be 0

  Join the build and the copy with `&&`.
- **Better later:** the two test verbs write another file name, or `stage-pi4.sh` refuses an image that holds the second string.

### H14. HIGH for the probe boot. The minute can be over before the owner has done anything, and the line still reads as a full answer
- The clock starts at `:: DESK: desktop armed` (`video/desktop_firmware.rs:586`, called from `arch/aarch64/syscall.rs:16733`). That is the end of the boot tests, not a person at a desktop. No login state is read (`main.rs:5627-5633`, `heapprobe.rs:109-124`).
- In old Pi 4 captures the DHCP lease comes before that line. USB finishes shortly before or after it (boot 10, boot 11, boot 12, pi1-b1). So USB and network are both up almost at once, the soak starts, and the readback follows 60 s later.
- A newly written card has no user, so by reading the first screen is "Create your administrator account" (`fs/users.rs:3205`, `video/login.rs:499`). The owner may still be typing a name when the readback prints.
- **Harm.** Step 3 of `metal.md` ("open a few windows, copy a file from the stick, use the network") falls after the readback and is not measured. The line says `UNCHANGED … desktop=1 usb=1 net=1` with no `WEAK`, and the table then says "the heap may grow". `desktop=1` is a fixed word in the format string (`heapprobe.rs:153,155`).
- The 60 s comes from the design (AARCH64-HEAP-MEASURE.md section 8). The builder followed it. In QEMU the soak began only after five minutes, so this did not show.
- **Fix.** Make the soak 10 minutes (`SOAK_MS = 600_000`), or keep the minute and read back again every minute until power-off, each time with the soak's age. The second is better: each line stands alone and the last one is the strongest. Change the times in `metal.md` to match.

### H15. MEDIUM for the probe boot. `metal.md` asks for the thing most likely to stop the machine before the answer
- With the probe the heap had 5,714 kB free at the desktop in QEMU, and a 4 MiB allocation stopped the machine in 3 of 3 runs at 48 MiB. The QEMU images had no login, network, USB or programs of the Pi card line, so the board may have less free.
- Step 3 says "open a few windows". The warning comes later, as the third sub-point of step 4.
- **Fix.** Order the use by worth. Copying a file and using the network make devices write memory; windows do not. Say: "Copy a file from the stick, then use the network. Do not open more than one window."

### H16. LOW. `metal.md` explains `bytes=` wrongly
It says "A smaller `bytes=` means the firmware reserved something inside the range." The code does not do that. `probe_range` (`frames.rs:849`) picks a window that is already free, so a reserve inside 32 to 288 MiB **moves** the window.
- **Case.** A reserve at 200 MiB gives `range=[0xca00000,0x1ca00000)` and `bytes=0x10000000`, which is larger.
- A smaller figure means no free 256 MiB was found, or the board reported less than 900 MiB.
- The comment at `frames.rs:846-847` ("the held heap lies inside it") is wrong in the moved case too. The code itself is right there: it fills what a grown heap would take.
- The instruction "if either is different, tell the seat" still leads to the right act.

### H17. LOW. The readback throws away a late stray write by our own kernel
`heapprobe.rs:140` calls `cache::invalidate_range` (`dc ivac`). If one of our cores wrote to the range and the line is still dirty in the cache, that write may be dropped and the word reads as unchanged. The comment's reason ("nothing of ours writes it") assumes what is being asked, and `metal.md` says CHANGED can be "a fault of our own".
- **Fix.** Use `cache::clean_invalidate_range`. A clean line is only dropped, so device writes are still seen.

### H18. LOW. How GATE-HEAPGROW can be dodged
It reads `unaos/scripts` (without `specs`), `unaos/builder`, `unaos/fixtures`, `unaos/crates/bootloader`, `tools`, the kernel's `Cargo.toml` and `unaos/arroyo`. It looks for the letters `heapgrow`. It does not see:
- the kernel source: a change to `frames.rs:793` that drops the `cfg!`, or a `cfg` alias in a `build.rs`;
- other `Cargo.toml` files and `.cargo/config.toml`;
- a name put together from parts in shell, or text after three spaces and `# ` on an `arroyo` line (`heapgrow-check.py`, `split("   # ")`);
- a line in `kernel8()` that starts with `echo ` and goes on with another command;
- files outside the repo, such as `~/unaos-bench/tools`. No tool there names the knob today.

The plain mistake (the knob in an env file or recipe) is caught. A `cfg` that lets the heap grow with the knob off would also turn the `[heap]` spec row red, but only on a board with a DTB.

### H19. LOW. `UNAOS_HEAPGROW=0` turns the knob on
`unaos/arroyo:12947` tests for "not empty". `UNAOS_HEAPGROW=0 ./arroyo kernel8-test` gives 256 MiB. The card verbs refuse any non-empty value, so this cannot reach a card. The off form is `UNAOS_HEAPGROW=`, as the docs say.

### H20. LOW. The README leaves out a row that leaned towards the big heap
"No spec row was red only with the knob on" is true. But `[wc-k] … AT-RISK` was red in 3 of 3 runs on, and in 1 of 3 off (`on1..3.reds`, `off1..3.reds`). In round 1 it was the other way round: red on the base, green on the change. Together that is 3 of 4 on and 2 of 4 off, which shows nothing. It should be in the table.

## 1. H1: the roads to another heap, knob off

| Machine | By reading |
|---|---|
| Pi 4 with a DTB | `grows` is false at compile time. 48 MiB at `0x2000000`. It moves up only if a reserve lies in 32 to 80 MiB, where the base would have sat on the reserve |
| Pi 4 without a DTB (mailbox) | The same. The hole of H1 is closed |
| Pi 4 with no RAM figure | The old boot region: 48 MiB at 32 MiB, `why=fallback` |
| Orin | Its own branch of `memory::init`, unchanged |
| QEMU virt | First Usable region of 48 MiB, unchanged |
| x86 | Not touched |

- **Where the knob is read.** Only in `arroyo`, at build time, into a cargo feature. The kernel never reads it when it runs.
- **Old build artifacts.** Cargo keeps feature sets apart, and `kernel8` rebuilds and wipes its folder each time. A finished `.img` is the one thing that can be stale (H13).
- **Feature unification.** No other feature or default names `heapgrow`, and `K8_FEATS` is the only list that adds it.
- **A variable left in a shell.** `kernel8`, `kernel8-install`, every `esp-*`, `jetson*`, `selfup-pak`, `vm-image` and `fat-img` stop with an error. The Orin and `esp-arm` builds do not map the knob at all. The menu verb builds no Pi card.
- **What a person sees.** The `kernel features:` banner is printed by the build, not on serial. On serial, `[heap] heapgrow image: …` and `mib=` name such an image.
- **Red once.** The README records `image-line-pi.env:43` going red. `gates --selftest` also has a plant.

## 2. The probe's memory

- **(a) Held at 48 MiB:** yes, `!cfg!(feature = "heapprobe")` at `frames.rs:793`, even if both knobs are set.
- **(b) What it writes.** Not a fixed range. `probe_range` picks from the same cut list that the heap and the pool use, and `probe_pieces` (`frames.rs:857`) cuts the heap again. On the expected board it is `[0x5000000, 0x12000000)`.

| Thing that must not be hit | How it is kept out |
|---|---|
| Image, page tables, `.bss`, core stacks | The linker refuses an image past 32 MiB (`pi-baremetal.ld`); `[0, 32 MiB)` is cut |
| The EL0 user block | Cut by address |
| The DTB | Cut by its address and size |
| `/reserved-memory`, `/memreserve/` | Cut. A list that cannot be read gives no fill at all (SKIP) |
| GPU share | Cut from the mailbox answer; the ARM banks stop below it |
| Framebuffer | Its address is read from the mailbox reply and cut if it lies in ARM memory. In the bench captures it is `0x3e330000`, in the GPU's share |
| initrd | None is configured (`pi-baremetal-config.txt`) |
| Driver buffers (USB rings, SD, network) | They come from the heap, which is cut |
| Frames pool | All of the range is cut before the pool is published, and the fill runs before the pool gives anything out and before the other cores start |

- **1, 2, 4 and 8 GB boards.** The window must end below 1 GiB, so the size does not matter. `config.txt` sets no `gpu_mem`; the default leaves about 948 MiB, over the 900 MiB line.
- **Left over:** memory the firmware uses and does not declare. That is the question itself. `metal.md` says plainly that the board may stop.
- **Mapped:** yes. `build_l1` (`arch/aarch64/boot.rs:256`) maps all of the first GiB as normal RAM.
- **(c) Can a hit be missed?** The word is made from its own address, so zeros or a copied block show up. Not seen: a write that ends before the fill, a write of the same value, a read, and H17.
- **Desktop never comes up:** no line is printed. There is no timeout for that case in the code. `metal.md` covers it with "10 minutes, then stop".
- **Can the probe halt the machine?** It allocates nothing and reads only mapped memory. I found no way.

## 3. `usb=1`, `net=1`, and the missing boot list

- **`usb=1`:** a keyboard was armed or a stick gave its first block, during the boot search only (`arch/aarch64/piusb.rs:2730`). A mouse alone does not count. `metal.md` says to plug in before power-on; it should add "a keyboard or a stick; a mouse alone does not count".
- **`net=1`:** a DHCP lease within 15 s of the network start. A cable plugged in later stays `net=0` for the whole boot. `metal.md` says "before power-on" for the cable but gives the "later does not count" warning only for USB.
- **No boot list:** the file with typed tests is not put on the card, so no test windows open by themselves after the desktop. The built-in boot tests still run and draw on the screen first. `metal.md` says only "carries no list of tests to run"; it should say what is seen.

## 4. `metal.md`, unclear steps and wording

| Place | Problem | Say |
|---|---|---|
| Section 1, after `cp` | Checks the build, not the file (H13) | The two `grep` lines above |
| Section 2, device check | Fine. The command that erases is exact, and the size and label are checked first | No change |
| 3.1 | See section 3 | "Later does not count, for the cable or for USB. A mouse alone is not enough: a keyboard or a stick is needed." |
| 3.2 | The owner is not told what the screen does first | "For some time the screen shows boot text and test windows that open and close by themselves. Do nothing until that stops." |
| 3.3 "Log in if it asks" | A new card has no account | "The card is new, so it asks you to make an account: a name and a password, typed twice. Any will do for this boot." |
| 3.3, use | Falls after the readback (H14); may stop the machine (H15) | "Copy a file from the stick, then use the network. Do not open more than one window." |
| 3.4 "after the desktop appears" | The clock runs from a serial line, and the account form may still be up | "The time counts from the serial line `:: DESK: desktop armed`, not from when you see the desktop." |
| 4, `bytes=` | Wrong (H16) | "A different range means the firmware reserved something there and the test moved. A smaller `bytes=` means no free 256 MiB was found." |

The rest is plain. The outcome table is clear, and "What UNCHANGED does not say" is honest.

## 5. H1 to H11

| | State | Where |
|---|---|---|
| H1 | Closed for a knob-off build. See H12 for a knob-on image | `frames.rs:793` |
| H2 | Closed. 80 to 96 MiB is filled | `frames.rs:849`, log `bytes=0xd000000` |
| H3 | Closed. Fill and readback ran in QEMU, both answers | README, `probe2.serial` |
| H4 | Closed | `arch/aarch64/piusb.rs:2730`, `heapprobe.rs:93-107` |
| H5 | Closed: wait for the line, stop at a stated time | `metal.md` 3.4 |
| H6 | Closed | `metal.md` section 4 |
| H7 | Closed | `metal.md` section 2 and the introduction |
| H8 | Open, accepted: the safe direction; now explained in `metal.md` | `frames.rs:711-724` |
| H9 | Closed | `frames.rs:658-665` |
| H10 | Closed, with a test leg | `frames.rs:748-755`, `:895` |
| H11 | Partly. See below | README |

**The six runs.** For RACE they are enough: it came in 3 of 3 runs at 48 MiB, so the big heap is not needed for it. For `[wc-j] vacate` they are not. It was green in all six, so its one red was never seen again on either side. Three green runs cannot rule out a rare effect of the big heap. LEDGER SR10720 says "neither follows the heap"; for vacate the right words are "not seen again in three runs". The load on the host also changed from 4 to 26 during the runs.

## 6. The kernel wall

- `213dc1782` alone is red by reading: `frames.rs` and `heapprobe.rs` grew, but their rows still carry the old sizes (23891 and 3778). The next commit, `9925f6edb`, fixes the rows. A bisect that lands on 213dc1782 meets a red gate; squash the two if that matters.
- At the tip the builder's `kw.log` says `red=0`.
- **Registry against 75e278347, three lines:** `frames.rs` 18553 to 24359 (SR10726); `heapprobe.rs` new at 4084 (SR10727); `mitem net_phy.rs::settled_ipv4 kernel` new; in this delta only the two sizes moved. No `raise` row, ceiling, seed or rule of the gate changed.
- The two raised sizes are growth with a ledger row each, which the gate allows. I do not count it as a loosened wall. The `size=` of `frames.rs` is 31% over the base, all of it physical-memory code.

## 7. Orin, x86 and the guarded files

- **This delta:** the Orin and x86 execute no changed kernel line. The one shared-reader file touched is `fdt_tegra.rs`, by one comment. In `arroyo` they meet only the new refusal, and only when the knob is set.
- **Whole branch:** the Orin runs nothing new; x86 has the two small changes the last review named.
- **Guarded files:** `player.rs`, `keymap.rs`, the una-abi crate, `xhci/mod.rs`, quartzite, bandy and `video/text.rs` are unchanged across 75e278347..1cc41f1c5.

## Not read

- The Pi firmware's and QEMU's sources. What the firmware puts in the DTB and in x0 is from old captures and general knowledge.
- `wm.rs`, `wcg.rs`, `v3d.rs`, `genet.rs` and `syscall.rs` beyond grep and short parts. That USB, SD and network buffers come from the heap was read from comments and grep, not traced one by one.
- `LAWS.md` and `PLAYBOOK.md`.
- The old Pi captures predate this image. They have no times that I used; only the order of lines.
- The full serial logs of the six runs: I searched them for the rows named here.
