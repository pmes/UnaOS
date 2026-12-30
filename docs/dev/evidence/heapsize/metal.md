# The one measuring boot of the Pi 4 (HEAPPROBE, LEDGER SR10721)

**The question.** The kernel heap has 48 MiB, from 32 to 80 MiB. We want to give it 256 MiB, from 32 to 288 MiB. Does the
firmware, or a device, write in the 208 MiB it would newly take? QEMU cannot answer this. One boot of the real board can.

**What the boot does.** It prints what the firmware says about memory. It fills the free part of that range with a pattern.
It waits until the desktop, USB and the network have been up together for one minute. Then it reads the range back and
prints one line. The heap stays at 48 MiB. Programs have 192 MiB less than usual on this boot, and the card carries no list of tests to run.

**What can go wrong.** If the firmware does use that memory, the pattern overwrites it, and the board may stop or lose its
picture. That is an answer too: keep the capture and switch off. The probe writes nothing to the card. The rest of the
image does write to it (logs, settings), as every image does.

## 1. Build and stage (the seat does this)

From `unaos/`:

    set -a; . scripts/image-line-pi.env; set +a
    UNAOS_HEAPPROBE=1 UNAOS_FBW=1920 UNAOS_FBH=1200 ./arroyo kernel8

The line `⚡ kernel features:` must contain `heapprobe` and must not contain `heapgrow`. Then:

    IMG=~/unaos-bench/flash/pi4/UnaOS-pi4-heapprobe-$(date -u +%Y%m%dT%H%MZ)-$(git rev-parse --short=7 HEAD).img
    cp target/UnaOS-pi4-baremetal.img "$IMG"; sha256sum "$IMG"

Write the boot's question in `~/unaos-bench/PLAYBOOK-pi4.md`, run `~/unaos-bench/tools/stage-pi4.sh "$IMG"`, and add the
line it asks for to `~/unaos-bench/flash/pi4/MANIFEST`. The card tool refuses an image that has no line there.

## 2. Write the card

**This erases the whole card.** Put in the Pi's card, and look before you write:

    lsblk -o NAME,SIZE,LABEL,MOUNTPOINTS /dev/mmcblk0

The size must be the Pi card's, and the label must not be `UNAOS-ORIN`. The tool does not check which card it is. Then, with
the full path of the staged image:

    ~/unaos-bench/tools/flash-pi4.sh ~/unaos-bench/flash/pi4/UnaOS-pi4-heapprobe-<stamp>-<git7>.img

It must end with `FLASH VERIFIED`.

## 3. Boot

1. Before power-on, plug in the serial probe, a network cable to a router that gives out addresses, a USB keyboard and
   mouse, and a USB stick if you have one. USB things plugged in later do not count for this test.
2. Check that the serial capture is running. Switch the board on from cold.
3. Log in if it asks. Then use it: open a few windows, copy a file from the stick, use the network.
4. **Leave it on until the line `[heapprobe] readback` appears in the capture.** Do not go by the clock.
   - The minute starts at the line `[heapprobe] soak begins`. The readback comes one minute later.
   - If USB or the network never comes up, the minute starts 5 minutes after the desktop.
   - So the readback comes at most **6 minutes after the desktop appears** (`:: DESK: desktop armed` in the capture).
   - Go easy: the heap is still small. In QEMU a heavy test used it up and stopped the machine. If the last lines say
     `memory allocation of … failed`, that is the small heap, not the answer. Boot again and open less.
   - How long this board takes to reach the desktop with this image has not been measured. If there is no desktop after 10
     minutes, or no readback 8 minutes after the desktop, stop. That boot gave no answer. Keep the capture.

## 4. Read

    awk 'index($0,"[heapprobe]") || index($0,"[heap]") || index($0,"[frames]")' <the capture>

If the capture holds older boots, read only the last one.

First check two lines. If either is different, the boot measured something else; keep the capture and tell the seat.

    [heap] source=dtb ram_mib=… window=[0x2000000,0x5000000) mib=48 why=held … at=boot
    [heapprobe] filled bytes=0xd000000 range=[0x2000000,0x12000000); …

A smaller `bytes=` means the firmware reserved something inside the range. The `filled [` lines show what was measured.
`why=fallback`, or `capped=1` on the `[frames] pool` line, means the board's memory list could not be read.

Then the answer, one line that starts `[heapprobe] readback`:

| Line | What it means | What next |
|---|---|---|
| `readback UNCHANGED … desktop=1 usb=1 net=1` | No write was seen in this boot, with a USB device in use and a network address leased. | The heap may grow, by a seat order (QUEUE HEAPMETAL). |
| `readback UNCHANGED … WEAK: …` | No write was seen, but the line names what was not running: no USB device was used, or no address was leased. | Fix the cable or the device, and boot again. |
| `readback CHANGED first=… words=…` | Something wrote there: the firmware, a device, or a fault of our own. `first=` is the lowest changed address, `last=` the highest, `words=` how many 8-byte words. `WEAK` does not matter here. | The heap must not grow over that address. Keep the capture. |
| `readback SKIP` | Nothing was free to fill. | No answer. Tell the seat. |
| no `readback` line | The board stopped, or was switched off too early. | No answer, unless it stopped by itself: then the last line matters. |

**What UNCHANGED does not say.** The probe sees a write only if it comes between the fill and the readback and changes the
word. It does not see memory the firmware only reads, a write that was over before the fill, or something that writes less
often than the board was on.

Keep the whole capture. The lines before the heap (`memory`, `reserved-memory`, `memreserve`, `dtb`, `mailbox`,
`framebuffer`, `image end`) are the board's memory map, which we have not recorded before.
