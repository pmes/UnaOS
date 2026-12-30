# The measuring boot of the Pi 4: the seat's part (HEAPPROBE, LEDGER SR10721)

The owner's guide is [metal.md](metal.md). This file is what the seat does before and after it.

## 1. Build and stage

From `unaos/`, in a clean tree at the commit the seat has named for this boot. Paste it as one piece: the copy happens only if
this build itself succeeded, so an old card file cannot slip through.

    SRC=target/UnaOS-pi4-card.img
    IMG=~/unaos-bench/flash/pi4/UnaOS-pi4-heapprobe-$(date -u +%Y%m%dT%H%MZ)-$(git rev-parse --short=7 HEAD).img
    test -z "$(git status --porcelain -uno)" \
      && ( set -a; . scripts/image-line-pi.env; set +a
           UNAOS_TESTF=0 UNAOS_HEAPPROBE=1 UNAOS_FBW=1920 UNAOS_FBH=1200 ./arroyo kernel8 ) \
      && test -s "$SRC" \
      && LC_ALL=C grep -a -o -F '[heapprobe] mailbox' "$SRC" \
      && ! LC_ALL=C grep -a -o -F '[heap] heapgrow image' "$SRC" \
      && cp "$SRC" "$IMG" && sha256sum "$IMG" || echo "STOP: nothing to stage"

The build must print this line, and the paste must end with a checksum, not with STOP:

    card check: UnaOS-pi4-card.img heapgrow=0 heapprobe=2 control=1 -> PASS

`PASS` says only that the big test heap is not in the file. That the probe is in it is `heapprobe=` not 0, and the first
`grep`. `target/UnaOS-pi4-qemu.img` is a test image and never goes on a card.

Write the boot's question in `~/unaos-bench/PLAYBOOK-pi4.md`, run `~/unaos-bench/tools/stage-pi4.sh "$IMG"`, and add the line
it asks for to `~/unaos-bench/flash/pi4/MANIFEST`. The card tool refuses an image that has no line there.

## 2. Before the owner starts

- Find the port of the Pi's serial probe. The guide says `/dev/ttyACM0`; if it is another, change it in the guide's steps 5 and 6.
- Stop any capture or watcher that holds that port, `pi-butler-watch.sh` too: two readers share the bytes, and each gets half.

## 3. Two things the QEMU boot of this card showed

- **Very little memory is free: 2,080 kB at the desktop in one boot, 3,816 kB in another** (`[heap] … at=desktop`). The board adds the network and USB on top,
  which QEMU does not have. If the capture ends with `memory allocation of … failed`, that is the small heap and no answer.
  The same card built without the file manager (`UNAOS_QUARRY=` set after image-line-pi.env) had 5,469 kB free, one boot. It
  answers the same question. The seat chooses; if so, "Quarry" leaves step 10 of the guide.
- **No account form comes.** The Pi's boot never asks for one (pi-queue PILOGINSERVICE), so the probe does not ask whether
  somebody logged in, and the desktop counts from `:: DESK: desktop armed`.

## 4. Read the whole capture

    LC_ALL=C awk 'index($0,"[heapprobe]") || index($0,"[heap]") || index($0,"[frames]")' ~/unaos-bench/capture/pi4-heapprobe/raw.log

Check two lines first. If either differs, the boot measured something else.

    [heap] source=dtb ram_mib=… window=[0x2000000,0x5000000) mib=48 why=held … at=boot
    [heapprobe] filled bytes=0xd000000 range=[0x2000000,0x12000000); …

A different range means the firmware reserved something there and the test moved. A smaller `bytes=` means no free 256 MiB was
found, or the board reported less than 900 MiB. The `filled [` lines show what was measured. `why=fallback`, or `capped=1` on
the `[frames] pool` line, means the board's memory list could not be read.

On a `readback` line:

| Word | Meaning |
|---|---|
| the number after `readback` | the minute, counted from the serial line `:: DESK: desktop armed` |
| `since_desktop_s=` | seconds since that line. It must rise by about 60 from line to line; several at once are one look, not several minutes |
| `usb=1` | a keyboard, a mouse or a stick was in use at that readback. A busy controller can give one false 0 |
| `net=1` | the cable was in at that readback, and a router gave an address when the network started |
| `CHANGED first= words= want= got=` | from the readback that first saw it (`at_readback=`), repeated in every later line: the memory itself changed. The firmware, a device, or a fault of our own that had already reached memory |
| `now_words=`, `now_last=` | from this readback |
| `OURS`, `ours_words=` | one of our own cores wrote there and the write was still in its cache: a fault of our own. The heap must not grow until it is found |
| `SKIP` | nothing was free to fill: no answer |

**What UNCHANGED does not say.** The probe sees a write only if it comes between the fill and a readback and changes the word.
It does not see memory the firmware only reads, a write that was over before the fill, or something that writes less often than
the board was on. The boot is almost idle on purpose, because the heap is small: it does not cover copying from a stick or
heavy network use.

Keep the whole capture. The lines before the heap (`memory`, `reserved-memory`, `memreserve`, `dtb`, `mailbox`,
`framebuffer`, `image end`) are the board's memory map, which we have not recorded before.
