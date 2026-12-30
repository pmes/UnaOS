# Review of 75e278347..6998fa191 (exec-heapsize, HEAPSIZE step 1 and HEAPPROBE)

Everything here is by reading, by sha. Nothing was built or run. Paths are relative to `unaos/crates/kernel/src/` unless they start with `unaos/` or `docs/`.

## Verdict

| Question | Answer |
|---|---|
| May 6998fa191 be pushed? | **Yes.** |
| May it be merged into the tree that boots the real Pi 4 and the MacBook Pro, probe off? | **Yes, for a card that carries the Pi DTB**, which `kernel8` stages. H1 names the case where a real Pi would grow; close it or accept it in words. |
| Is the probe build fit for the one attended Pi boot? | **Not yet.** Fix H2, H3, H4 and H5 first. All are small. |

## Findings

### H1. MEDIUM. A real Pi 4 booted without a DTB grows its heap to 256 MiB, against the order
`frames.rs:785`: `grows = src == Mailbox && dtb.1 == 0 && dtb.0 < HEAP_LO`.
- **The normal metal path holds.** The firmware passes a DTB (recorded at `0x2eff2700`, `arch_arm64.md:154`). `boot.rs:1294-1309` reads its size, and `mem_banks` gives `source=dtb`. If its `/memory` cannot be read, the source is the mailbox but `dtb.1 != 0`, so it still holds. If its header is refused, the pointer is above 32 MiB, so it still holds.
- **The hole.** The test asks "was there a DTB?", not "is this QEMU?". If the card has no `bcm2711-rpi-4-b.dtb`, x0 is 0 or a low address. A real Pi then answers the mailbox tag with about 948 MiB, which is over 900, and the heap becomes 256 MiB. (What the firmware puts in x0 and in the tag is from general knowledge of the board, not from this tree.)
- **How it can happen.** `unaos/arroyo:13246` stages the DTB. `unaos/scripts/make-pi-install-src.sh:84-87` stages kernel8, config, start4 and fixup4, and no DTB. A card cloned from that source has none. A hand-made card or a lost file does the same.
- **Harm.** Limited. The base already gave the memory from 96 MiB up to programs in this case, and USB and network need the DTB anyway. But it is an unmeasured heap on metal, and nothing on the wire calls it wrong.
- **Fix.** Add a positive sign of QEMU (for example a knob that only `kernel8-test` sets), or state the exception in the comment and in HEAPMETAL.

### H2. HIGH for the probe boot. 80 to 96 MiB is never measured, and the grown heap will use it
`heapprobe.rs:19` has `LO = 96 MiB`. The held heap is `[32, 80)` MiB. The pool starts at 96 MiB (`frames.rs:672`). So nobody uses or tests `[80, 96)` on this boot. The planned heap is `[32, 288)`, which covers it.
- **Case.** The firmware writes at 0x5400000. The probe says UNCHANGED, the heap grows, and the heap is corrupted.
- The base has the same gap, so no earlier boot has exercised those 16 MiB through the heap or the pool either.
- **Fix.** `LO = 80 << 20`. `sources` and `probe_pieces` already cut the heap itself. The full size becomes `0xd000000`; change `metal.md` and the HEAPMETAL row in `pi-queue.md`.

### H3. MEDIUM for the probe boot. The fill and the readback have never run anywhere
On QEMU raspi4b the heap is `[32, 288)`, so `probe_pieces` returns nothing and the probe prints SKIP (`heapprobe.rs:79-81`). The ledger says "never booted". The first run of this code would be the owner's one boot.
- **Fix.** Hold the heap when the probe is built in: `grows = !cfg!(feature = "heapprobe") && ...`. Then QEMU runs the fill, the wait and the readback. Run it once for UNCHANGED, and once with one planted write for CHANGED. This also makes the probe work on a Pi with no DTB.

### H4. MEDIUM for the probe boot. `usb=1` and `net=1` say less than `metal.md` claims
- `piusb.rs:2729` sets the USB flag at the end of `enumerate`, whatever happened. The empty-ports exit and the deadline exit both reach it. `usb=1` can mean that no device was found.
- `net_phy.rs:324` answers once an address is settled, and `net_phy.rs:459` also records the static fallback. `net=1` can mean that nothing answered.
- **Case.** The cable is loose and the keyboard is not seen. The line reads `usb=1 net=1`, and the table says "the heap may grow".
- **Fix.** Print the lease flag (`settled_ipv4().1`) and whether a USB device was found. Or have `metal.md` require the lines `NET: DHCP lease` and `keyboard ARMED` or `mass storage ready` in the same capture.

### H5. MEDIUM for the probe boot. "At least seven minutes" can be too short
`heapprobe.rs:114`: the longest wait is 300 s after the desktop, or 60 s after all three are up. If USB or the network comes up just before 300 s, the readback comes about 360 s after the desktop is armed. That leaves 60 s of the seven minutes for power-on, USB enumeration (up to 30 s) and the witness cascade that arms the desktop (`syscall.rs:16733`). I found no metal figure for that time.
- **Fix.** "Leave it on until the `[heapprobe] readback` line appears. If it has not come after 15 minutes, stop."

### H6. LOW. UNCHANGED is weaker than the table says
The probe sees writes made between the fill and the readback, and only if they change a value. It does not see a write the firmware finished before the fill, memory the firmware only reads, or something that writes less often than the soak. A stray write by our own kernel also reads as CHANGED. `metal.md` should say "no write was seen in this boot" and "firmware, a device, or a fault of ours".

### H7. LOW. `metal.md` is plain, but its write step points elsewhere
"Stage and write it the usual way (PLAYBOOK, LAWS section 6)" is the one step where a mistake can erase a disk. Give the exact command there. Also, "the probe writes nothing to the card" is right for the probe, but the image around it may write to the card as any image does. Say so.

### H8. LOW. New fail-closed path on metal
`frames.rs:719-723`: a `/memreserve/` list with more than 16 entries, or with no end, empties the frames pool. The base would have kept a pool. The heap then takes the old fallback. This is the safe direction, and the `[heap] why=fallback` line and `capped=1` show it. The recorded base DTB has one entry, page 0. The final list on metal is not recorded.

### H9. LOW. `base()` makes a `&mut` on every call
`frames.rs:659`: after boot, `heap_say("desktop")` calls it from the render task while `&'static` borrows of the same static may exist. Nothing writes after the first call, so I see no practical fault. The comment "single-threaded boot window" is no longer true for that caller. Read through `&*` once `done` is set.

### H10. LOW. Two adjacent banks are not joined before the choice
`lowest` (`frames.rs:747`) looks at one range at a time and `raw` is not merged. Banks `[0, 200)` and `[200, 948)` would move a 256 MiB window to 200 MiB, not 32. Still safe. No known Pi map does this below 1 GiB.

### H11. LOW. The cause of the new reds is open. By reading they look like timing
See section 6.

## 1. The metal question, probe off

| Item | By reading |
|---|---|
| Heap place and size | 48 MiB at `0x2000000`, as before, unless a reserve lies in 32 to 80 MiB. Then it moves up to the next free place (the base would have sat on the reserve) |
| Pool contents | Same as the base, less any `/memreserve/` entry above 96 MiB. The heap cut falls inside the old low cut |
| The "96 MiB low cut" | `[0, 96 MiB)` is never pooled: stub, image, stacks and the old 64 MiB heap region. Keeping it wastes 16 MiB on a held board. It is a safe departure from the measure, and it is the source of H2 |
| Anything the kernel needs in the removed frames | None found. The pool only loses frames; the image and stacks were never in it |
| Pool too small | No. The recorded DTB reserve is page 0 |
| Order | The DTB walk and the VideoCore tag now run just before the heap exists, not just after. The MMU, the UART and the mailbox (framebuffer call) are already up in `build_boot_info`. The path allocates nothing. The number of mailbox calls is the same |
| New work at run time | One comparison per paced strip pass, and two `[heap]` lines |

**`fdt_tegra.rs` and the Orin.** It is the shared DTB parser; the Pi path uses it too. The hunk only adds two functions at the end, `mem_reserve` and `reserved_unplaced`. Their only callers are the Pi's `frames::reserved` and the probe. The Orin's heap selector and ladder still read `reserved_carveouts` and `pcie_dma_windows`, both unchanged. The Orin's `sources` and its `memory::init` branch are unchanged. **Nothing the Orin boot reads from this file changes.**

**MacBook Pro.** The x86 path changes in two small ways: `Build.names` holds 12 entries, not 8, and the `:: FRAMES:` line gains `window=1`. `x86-test.spec:237` still matches.

## 2. The window choice

- **Overlap and order.** `cut` rounds outwards to 2 MiB and handles a split, an unsorted list and overlapping entries. An overlapping bank would be counted twice in `ram`, which only matters at the 900 MiB line.
- **Overflow.** Bank and reserve ends use saturating adds, and `lowest` uses checked adds. The DTB, VideoCore and framebuffer sums are plain adds on firmware values below 4 GiB.
- **Empty list.** `None`, then the old boot region, with `why=fallback`.
- **What is cut from `[32, 288)`:** image and stacks (linker limit and low cut), DTB, `/reserved-memory` with `reg`, `/memreserve/`, VideoCore share, and the framebuffer when it is in a bank. The DTB was recorded at about 752 MiB and CMA at 768 MiB, both clear of the window.
- **By luck, not by a cut:** an initramfs (none is configured), and any firmware use that is not declared. That is the question the probe exists for.
- **Mapping.** `build_l1` maps the first GiB as Normal, inner-shareable, before the heap exists.
- **`unsafe`.** The new blocks in `base`, `heap_window`, `heap_say`, `mem_reserve` and `heapprobe` mostly carry a reason. The `STAGE` read in the probe hook (`frames.rs:779`), the virt read in `heap_say` and the slice in `reserved_unplaced` do not.

## 3. Users of HEAP_SIZE

No cap was raised. `BOUND`, `IMAGE_CAP`, `FACE_LATE_MAX`, the glyph cache and the Orin uses still read 48 MiB, which is conservative. `wincap.rs` reads the live heap, so QEMU goes from 12 to 64 programs. That is correct, and it makes the QEMU run heavier. `heap_size()` itself is read only by the `[heap]` line.

## 4. The probe

- **Off by default.** The module and every call site are behind the feature. Only `kernel8` maps the knob, and it is not on the Pi image line. The `arm-pi` check leg names it, for type-checking only.
- **Range kept out.** The pool cuts all of it. The heap and DMA buffers are outside it on a held board. The framebuffer, DTB and declared reserves are taken out of the filled pieces.
- **Cache handling is right:** clean and invalidate after the fill, invalidate before the read.
- **Cost.** 25 million word writes and as many reads, plus 3 million cache lines each way. My estimate is under a second each; it is not measured. The readback holds the render task for that time.
- It writes to no disk. It prints one result line.

## 5. Other files

- `piusb.rs`: one flag for the probe, behind the feature. `main.rs`: two calls folded onto existing lines.
- `arroyo`: the knob, its banner line and the check leg only. `banner-cert.sh`, `knob-parity.sh` and `kernelwall.registry`: rows only.
- The specs require the `[heap]` line and forbid `why=fallback`. The README records the boot row going red once on a planted `mib=240`. The desktop row was red only because the base capture has no such line.
- The dtb half of the boot row accepts any window address, so a moved heap on metal would still pass.

## 6. The new reds

- **`[wc-j] vacate`** (`video/wm.rs:22318`) paints a window whose pixels are a static in the image, then reads the panel back at once. The heap's size does not enter that check. `PARITY.md` section 5.5f records it red at 1920x1200 on an older base and calls it a host-speed effect. QUEUE FOLDFIXTURES records it passing and failing across boots of one image.
- **`[wc-g]` RACE-PRESENT** (`video/wcg.rs:4004`) means the pixels changed between the present and the copy. Section 5.5f lists `RACE-*` in the same signature.
- By reading I found no overlap of heap and pool that could cause either. Timing can change, because more programs now run. One run on each side cannot settle it.
- **Cheap test:** the same image with the heap held at 48 MiB, three runs each. The builder also saw `cks_after_us` at about eight times `cks_blit_us`; look at that in the same runs.

## 7. Guarded files

Unchanged in the delta: `player.rs`, `keymap.rs`, the una-abi crate, `xhci/mod.rs`, quartzite, bandy, `video/text.rs`, `fat.rs`, `mmu_tegra*.rs`, `sdmmc_tegra.rs`. The one tegra-named file touched is `fdt_tegra.rs` (section 1).

## Not read

- The builder's raw captures. I read only the excerpts in the evidence README.
- Most of `wm.rs`, `wcg.rs`, `syscall.rs`, `main.rs` and `piusb.rs`; the allocator crate; `mmu_tegra.rs` beyond grep.
- `LAWS.md` and `PLAYBOOK.md` beyond grep. The Pi firmware's and QEMU's sources.
- The search for fixed addresses inside 96 to 288 MiB was a grep of the kernel's `src`, not a full audit.
