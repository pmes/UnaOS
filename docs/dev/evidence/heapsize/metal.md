# The one measuring boot of the Pi 4 (HEAPPROBE, LEDGER SR10721)

**The question.** May the kernel heap grow over the memory from 96 MiB to 288 MiB on the real board? If the firmware or a
device writes there without telling us, it may not. QEMU cannot answer this.

**What the boot does.** It prints what the firmware says about memory, fills the free part of that range with a pattern,
and reads it back one minute after the desktop, USB and the network are all up. The heap stays at 48 MiB. The range is
kept away from programs, so they have 192 MiB less on this boot. Nothing outside the range is written by the probe.

**What could go wrong.** If the firmware does use that memory, the pattern overwrites it, and the board may stop or lose
its picture. That is an answer too: note the last serial line and switch off. The probe writes nothing to the card.

## Build

From `unaos/`, the Pi image line plus the knob:

    set -a; . scripts/image-line-pi.env; set +a
    UNAOS_HEAPPROBE=1 UNAOS_FBW=1920 UNAOS_FBH=1200 ./arroyo kernel8

The line `⚡ kernel features:` must contain `heapprobe`. The card image is `unaos/target/UnaOS-pi4-baremetal.img`; stage and
write it the usual way (PLAYBOOK, LAWS §6). It is a measuring image, not one to keep using.

## Boot

1. Connect the serial probe, a network cable, and a USB keyboard and mouse. A USB stick as well is better.
2. Start the serial capture, then switch the board on from cold.
3. Log in if it asks. Open a few windows, copy a file from the stick, use the network.
4. Leave it on for at least seven minutes, then stop the capture.

## Read

    awk 'index($0,"[heapprobe]") || index($0,"[heap]") || index($0,"[frames]")' <capture>

The answer is the one line that starts `[heapprobe] readback`:

| Line | Meaning |
|---|---|
| `readback UNCHANGED … soak_s=60 desktop=1 usb=1 net=1` | Nothing wrote there while all three ran. The heap may grow (QUEUE HEAPMETAL). |
| `readback CHANGED first=… words=…` | Something writes there. The heap must not grow over that address. Keep the capture. |
| `readback UNCHANGED … usb=0` or `net=0` | It gave up waiting after five minutes. The boot does not count for the part that shows 0. |
| `readback SKIP` | Nothing was free to fill. The lines above it say what holds the range. |
| no `readback` line | The boot did not get that far. It carries no answer. |

Compare `bytes=` with `0xc000000`, which is the whole range. If it is smaller, a reserve lies inside, and the `filled` lines
show what was measured. Keep the whole capture: the lines before the heap (`memory`, `reserved-memory`, `memreserve`, `dtb`,
`mailbox`, `framebuffer`, `image end`) are the board's memory map, which we have not recorded before.
