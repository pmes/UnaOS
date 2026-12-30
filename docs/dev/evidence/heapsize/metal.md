# The one measuring boot of the Pi 4 (HEAPPROBE, LEDGER SR10721)

**The question.** The kernel heap has 48 MiB, from 32 to 80 MiB. We want to give it 256 MiB, from 32 to 288 MiB. Does the
firmware, or a device, write in the 208 MiB it would newly take? QEMU cannot answer this. One boot of the real board can.

**What the boot does.** It prints what the firmware says about memory. It fills the free part of that range with a pattern.
From the desktop on it reads the range back every minute and prints one numbered line each time, for as long as the board is
on. The last line is the strongest. The heap stays at 48 MiB. Programs have 192 MiB less than usual on this boot. The card
carries no list of typed tests, so no test windows open by themselves after the desktop; the tests built into the kernel
still draw on the screen before it.

**What can go wrong.** If the firmware does use that memory, the pattern overwrites it, and the board may stop or lose its
picture. That is an answer too: keep the capture and switch off. The probe writes nothing to the card. The rest of the
image does write to it (logs, settings), as every image does.

## 1. Build and stage (the seat does this)

From `unaos/`:

    set -a; . scripts/image-line-pi.env; set +a
    UNAOS_HEAPPROBE=1 UNAOS_FBW=1920 UNAOS_FBH=1200 ./arroyo kernel8

The card build writes `target/UnaOS-pi4-card.img`. The test verbs write `target/UnaOS-pi4-qemu.img`, which must never go on a
card. The build deletes the old card file first and ends with this line; without `PASS` there is no card file:

    card check: UnaOS-pi4-card.img heapgrow=0 heapprobe=<not 0> control=<not 0> -> PASS

Then look at the FILE yourself, and copy it only if it is right. Paste this as one piece:

    SRC=target/UnaOS-pi4-card.img
    IMG=~/unaos-bench/flash/pi4/UnaOS-pi4-heapprobe-$(date -u +%Y%m%dT%H%MZ)-$(git rev-parse --short=7 HEAD).img
    test -s "$SRC" \
      && LC_ALL=C grep -a -o -F '[heapprobe] mailbox' "$SRC" \
      && ! LC_ALL=C grep -a -o -F '[heap] heapgrow image' "$SRC" \
      && cp "$SRC" "$IMG" && sha256sum "$IMG" || echo "STOP: not a probe card, nothing to stage"

It must print `[heapprobe] mailbox` (the probe is in the file), must not print `[heap] heapgrow image` (the big test heap is
not), and must end with the checksum. If it says STOP, do not go on.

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

Do only what is listed here. The heap is small on this boot (about 5.7 MB was free at the desktop in QEMU), and opening
windows or programs can use it up and stop the board before the answer.

1. **Before power-on**, plug in the serial probe, a USB keyboard, a USB mouse, and a network cable to a router that gives out
   addresses. Later does not count for the cable. Leave everything plugged in until the end.
2. Check that the serial capture is running. Switch the board on from cold.
3. For some time the screen shows boot text and test windows that open and close by themselves. Do nothing until that stops.
4. The card is new, so it asks you to make an account: a name and a password, typed twice. Any will do for this boot. Do not
   use a password you use elsewhere.
5. At the desktop, move the pointer around for a few seconds, about once a minute. Open nothing.
6. Go on for **ten minutes after you made the account**. Longer is better. Each minute the capture gets one more line that
   starts `[heapprobe] readback`. The first comes one minute after the serial line `:: DESK: desktop armed`, not after you
   see the desktop.
7. Switch off, and read the last line.

If the last lines say `memory allocation of … failed`, that is the small heap, not the answer. Keep the capture and boot again.
How long this board takes to reach the desktop with this image has not been measured. If there is no desktop after 10 minutes,
or no `readback` line 3 minutes after `:: DESK: desktop armed`, stop. That boot gave no answer. Keep the capture.

## 4. Read

    awk 'index($0,"[heapprobe]") || index($0,"[heap]") || index($0,"[frames]")' <the capture>

If the capture holds older boots, read only the last one.

First check two lines. If either is different, the boot measured something else; keep the capture and tell the seat.

    [heap] source=dtb ram_mib=… window=[0x2000000,0x5000000) mib=48 why=held … at=boot
    [heapprobe] filled bytes=0xd000000 range=[0x2000000,0x12000000); …

A different range means the firmware reserved something there and the test moved. A smaller `bytes=` means no free 256 MiB was
found, or the board reported less than 900 MiB. The `filled [` lines show what was measured. `why=fallback`, or `capped=1` on
the `[frames] pool` line, means the board's memory list could not be read.

Then the answer: the **last** line that starts `[heapprobe] readback`.

    awk 'index($0,"[heapprobe] readback")' <the capture> | tail -1

The number after `readback` counts the minutes. `since_desktop_s=` is the time since the desktop was armed. `user=1` means
somebody had logged in, `usb=1` that a keyboard, a mouse or a stick was in use, `net=1` that the cable was in and a router had
given an address. Those three are only what was true at that readback, so look at the earlier lines too.

| Last line | What it means | What next |
|---|---|---|
| `UNCHANGED … user=1 usb=1 net=1`, and at least ten lines in a row before it say the same | No write was seen in that time, with a person logged in, a USB device in use and a network address leased. | The heap may grow, by a seat order (QUEUE HEAPMETAL). |
| `UNCHANGED … WEAK: …`, or fewer than ten such lines | No write was seen, but something was not running, and the line names it; or the time was short. | Fix it, and boot again. |
| `CHANGED first=… words=… at_readback=…` | The memory itself changed: the firmware, a device, or a fault of our own that had already reached memory. `first=`, `words=`, `want=` and `got=` are from the readback that first saw it (`at_readback=`) and stay in every later line. `now_words=` and `now_last=` are from this readback. `WEAK` does not matter here. | The heap must not grow over that address. Keep the capture. |
| `OURS first=… words=…` | One of our own cores wrote there, and the write was still in its cache: a fault of our own, not the firmware. | The heap must not grow yet. Keep the capture. |
| `SKIP` | Nothing was free to fill. | No answer. Tell the seat. |
| no `readback` line | The board stopped, or was switched off too early. | No answer, unless it stopped by itself: then the last line matters. |

`ours_words=` in a CHANGED line counts writes of the `OURS` kind seen in the same boot.

**What UNCHANGED does not say.** The probe sees a write only if it comes between the fill and a readback and changes the
word. It does not see memory the firmware only reads, a write that was over before the fill, or something that writes less
often than the board was on.

Keep the whole capture. The lines before the heap (`memory`, `reserved-memory`, `memreserve`, `dtb`, `mailbox`,
`framebuffer`, `image end`) are the board's memory map, which we have not recorded before.
