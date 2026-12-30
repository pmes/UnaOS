# The measuring boot of the Pi 4: the seat's part (HEAPPROBE, LEDGER SR10721)

The owner's guide is [metal.md](metal.md). This file is what the seat does before and after it.

## 1. Build and stage

From `unaos/`, in a clean tree at the commit the seat has named for this boot. Paste it as one piece: the copy happens only if
this build itself succeeded, so an old card file cannot slip through.

    SRC=target/UnaOS-pi4-card.img
    IMG=~/unaos-bench/flash/pi4/UnaOS-pi4-heapprobe-$(date -u +%Y%m%dT%H%MZ)-$(git rev-parse --short=7 HEAD).img
    test -z "$(git status --porcelain -uno)" \
      && ( set -a; . scripts/image-line-pi.env; set +a; export UNAOS_QUARRY=
           UNAOS_TESTF=0 UNAOS_HEAPPROBE=1 UNAOS_FBW=1920 UNAOS_FBH=1200 ./arroyo kernel8 ) \
      && test -s "$SRC" \
      && LC_ALL=C grep -a -o -F '[heapprobe] mailbox' "$SRC" \
      && ! LC_ALL=C grep -a -o -F '[heap] heapgrow image' "$SRC" \
      && ! LC_ALL=C grep -a -o -F '[quarry] navigate' "$SRC" \
      && cp "$SRC" "$IMG" && sha256sum "$IMG" || echo "STOP: nothing to stage"

The build must print this line, and the paste must end with a checksum, not with STOP:

    card check: UnaOS-pi4-card.img heapgrow=0 heapprobe=2 quarry=0 control=1 -> PASS

`PASS` says only that the big test heap is not in the file. That the probe is in it is `heapprobe=` not 0, and the first
`grep`. That the file manager is not is `quarry=0`, and the third: it is left out (`UNAOS_QUARRY=`) to keep memory free. `target/UnaOS-pi4-qemu.img` is a test image and never goes on a card.

Then three steps, in this order. `stage-pi4.sh` writes nothing; it only answers yes or no.

1. **Write the question.** `stage-pi4.sh` wants a file that is newer than the image, by default `~/unaos-bench/PLAYBOOK-pi4.md`,
   which is not on this machine. Give it one of its own, now, after the copy. It does not read what is in it; a person does:

       printf '%s\n' "Image: $(basename "$IMG")" \
         "The one question: does anything write in 80 to 288 MiB while USB and the network are in use? (HEAPMETAL)" \
         "Watch for: [heapprobe] readback each minute; 'memory allocation of ... failed' = out of heap, no answer." \
         > "$IMG.question.md"

2. **Ask it.** The paste in step 3 does. It must say `GATE PASSED`. `stage-pi4.sh` refuses with exit 3 if the image is not
   there, and with 5 if the question file is missing or older than the image.
3. **Add the image to the MANIFEST.** `flash-pi4.sh` refuses an image unless one line there holds its file name and, after it,
   `sha256=` with the first eight characters of its checksum. This adds the line only if the gate passed:

       SHA=$(sha256sum "$IMG" | cut -c1-8)
       ~/unaos-bench/tools/stage-pi4.sh --playbook "$IMG.question.md" "$IMG" && {
       echo "$(basename "$IMG") sha256=$SHA staged=$(date -u +%Y%m%dT%H%MZ) built-from=$(git rev-parse --short=8 HEAD) by=seat knobs=\"image-line-pi.env, UNAOS_QUARRY empty, UNAOS_HEAPPROBE=1, UNAOS_TESTF=0, 1920x1200\" content=heapprobe" >> ~/unaos-bench/flash/pi4/MANIFEST
       echo "for the owner: sha $SHA"; }

   Give the owner that last line. `flash-pi4.sh` prints the same eight characters (guide, step 2).

## 2. Before the owner starts

- Write the size of the Pi's card into step 1 of the guide, as `lsblk` prints it. `flash-pi4.sh` checks neither the card nor whether
  it is mounted; the guide's step 1 does.
- `FLASH VERIFIED` compares the first 1 MiB only, which holds no byte of the kernel. The `[heapprobe]` lines show the right one started.
- Find the port of the Pi's serial probe. The guide says `/dev/ttyACM0`; if it is another, change it in the guide's steps 5 and 6.
- Stop any capture or watcher that holds that port, `pi-butler-watch.sh` too: two readers share the bytes, and each gets half.

## 3. Two things the QEMU boot of this card showed

- **Little memory is free: 5,874 kB at the desktop** (`[heap] … at=desktop`). With the file manager it was 2,080 kB in one boot
  and 3,816 kB in another, which is why this card goes without. The board adds the network and USB on top, which QEMU does not
  have. If the capture ends with `memory allocation of … failed`, that is the small heap and no answer.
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
