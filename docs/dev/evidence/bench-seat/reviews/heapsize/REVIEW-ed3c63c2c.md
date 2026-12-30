# Review of 68cce61cf..ed3c63c2c (exec-heapsize, closing round)

By reading, by sha. I built nothing and booted nothing. I read the three bench tools and the MANIFEST tail. I ran awk over the builder's saved serial logs in `exec/scratch/heapsize/`, and tried the guide's awk line and the grep chain on them and on a stand-in file. Findings go on from H31.

## Verdict

| Question | Answer |
|---|---|
| May ed3c63c2c be pushed? | **Yes.** |
| May it be merged with the growth knob off? | **Yes.** With both knobs off, no executed kernel code differs from 68cce61cf. |
| May the probe card be BUILT from ed3c63c2c? | **Yes.** No code change is needed. |
| May it be HANDED TO THE OWNER with `metal.md` as it stands? | **No. Four text edits first: H32, H33, H34, H35.** The exact words are below. The LOW ones are advice. |

## Findings that block the hand-over (all text, in `docs/dev/evidence/heapsize/metal.md`)

### H32. MEDIUM. Step 12 asks the owner to see a line that is gone in about a second
- `metal.md:61-62`: "Look at the second window. *You will see* a line with `[heapprobe] readback` for each minute."
- That window is `tail -f` of everything. In the builder's own QEMU boot of this card (`cardnq.serial`) there are **3,366 to 3,701 other lines between two readbacks**, about 60 a second. Most are `[click2] depth …`. The two earlier card boots show 1,300 to 4,700.
- **Case.** The boot runs well. The owner looks, sees no such line, and obeys `metal.md:9`: "If you do not see what is written, stop and tell the seat." The one boot is lost.
- **Replace step 12 with:**

      12. After three minutes, open a third window and paste this. Paste it again at the end of the fifteen minutes.

             LC_ALL=C awk 'index($0,"[heapprobe] readback")' ~/unaos-bench/capture/pi4-heapprobe/raw.log | tail -3

          *You will see* up to three lines with `[heapprobe] readback` and a number that has grown since the last time. The second
          window runs too fast to read; that is normal. If there is no such line after five minutes, tell the seat before
          you pull the power.

### H33. MEDIUM. The check in step 1 lets a wrong card through
- `metal.md:17`: "Its size must be the Pi card's, and no label may be `UNAOS-ORIN`."
- `flash-pi4.sh:9` always writes `/dev/mmcblk0`. It checks the image and that the target is a block device. It never checks which card it is. LEDGER SO50 and SP17 say this is how an Orin card was once overwritten.
- **Case.** The bench has had other cards in that reader with other labels or none: `UNAOS-DATA` (1.9 GB, `evidence/orin27/UNAOS-DATA-card-registers.txt`) and a 29 GB card with no label (`rmbp-queue.md:246`). Neither says `UNAOS-ORIN`. The guide does not say what size the Pi's card is.
- A Pi image made by `make-pi-img.sh` always has the label `UNAOS-PI` (line 161), so the guide can ask for that.
- **Replace the sentence with:** "*You will see* one card with the label `UNAOS-PI` and the size **<the seat writes it here>**. If the label or the size is different, or there is no label, do not go on. Tell the seat."

### H34. MEDIUM. Nothing makes sure the card is not mounted
- Step 1 shows `MOUNTPOINTS` but does not say what to do with it. `flash-pi4.sh` does not look either. The repo's own Orin recipe says "must be unmounted" (`unaos/arroyo:11699`).
- **Case.** The desktop mounts the card by itself when it goes in. The tool writes underneath the mounted volume. When that volume is let go, the computer can write old file-table data over the new image. `FLASH VERIFIED` would not show it (H38).
- **Add to step 1:** "If a path stands under `MOUNTPOINTS`, paste `udisksctl unmount -b /dev/mmcblk0p1` and then the `lsblk` line again. Nothing may stand there now."
- **Add to step 3:** "If the computer has opened the card again, eject it first."

### H35. MEDIUM. Two answers fit when the Pi stops late
- `metal.md:73` says all ten `UNCHANGED` and no `WEAK` is good. `metal.md:79` says the Pi stopping by itself is no answer.
- **Case.** The heap runs out in minute 13. The last ten lines are all good. The owner reads the first bullet and reports "good". The seat never hears of the stop. A stopped Pi stays stopped (`kstack::halt`), so the owner can see it, but the guide never says what a stop looks like.
- The stop screen itself says "UnaOS stopped." and "Turn the power off and on to start again." (`stopscreen.rs:19-22`). If the owner does that, a second boot goes into the same recording, and step 15 then shows only the second one.
- **Add to step 11:** "If the pointer stays still for more than ten seconds while you move the mouse, or the screen says `UnaOS stopped.`, the Pi has stopped by itself. Write down the time and go to step 13. Do not switch it on again, even if the screen says so."
- **Start the first bullet with:** "**The Pi was still running when you pulled the power, all ten say `UNCHANGED`, and none says `WEAK`: good.**"

## Findings that do not block

### H36. LOW. Two things the owner will meet and the guide does not say
- `flash-pi4.sh` uses `sudo`, so it asks for a password. Add to step 2: "It asks for your password."
- The commands need a normal terminal. Inside the toolbox `lsof` says "free" while the port is held (LAWS.md:746-748). Add at line 9: "Use a normal terminal window of the computer, not the toolbox."

### H37. LOW. `MESS:` may not be the very first line
- `metal.md:52` says "the first ones starting with `MESS:`". The UART is on in the card: `pi-baremetal-config.txt:11-12` has `enable_uart=1` and `uart_2ndstage=1`, and `arroyo:13241` copies it to `config.txt`.
- An older capture quoted in `line-butler.py:114` also has `Read start4.elf bytes …`, which carries no `MESS:`.
- **Better:** "new lines within a minute, some of them with `MESS:`."

### H38. LOW. `FLASH VERIFIED` says less than it sounds
- `flash-pi4.sh:36` compares the first 1 MiB. The first partition starts at exactly 1 MiB (`make-pi-img.sh`, `P1_START=2048`). So the check covers the partition table and an empty gap, not one byte of the kernel.
- `dd` with `conv=fsync` still stops on a write error. For this boot that is enough; the first `[heapprobe]` lines on serial show that the right kernel started. Better tool: compare the whole image length. That is bench tooling, not this branch.

### H39. LOW. One false `net=0` sends the owner back to step 1
- `genet.rs:1540-1542` reports the link as down if the network device is busy for 200 ms. That is the same kind of false 0 as for USB. The guide forgives one line only for USB.
- **Better:** "If only one line of the ten says `WEAK`, it does not matter: count it as good."

### H40. LOW. Seat steps that are not tied together
- `seat.md:43-45`: the MANIFEST line is added whether or not step 2 said `GATE PASSED`. The tool's design is that a refused image has no line. Join them: `~/unaos-bench/tools/stage-pi4.sh "$IMG" && { … }`.
- `seat.md:36` writes the playbook with `>`. If a `PLAYBOOK-pi4.md` is there by then, it is lost without a word. Use `--playbook` with a file name of its own.
- The three steps need `$IMG` from the first paste. In a new shell it is empty. By reading, that does no harm: the gate says usage, and the flash tool refuses the image.

### H41. LOW. The heap on the real board is still unseen
- See section 5. No edit beyond H35.

## 1. The kernel change

- Only `heapprobe.rs` changed: `user` is gone from the question, from the `WEAK` word and from the line. `usb` and `net` are as before. The number of `{}` fits the arguments.
- **Does anything still wait for a login?** Not in the probe. `genet_bringup` runs at boot (`main.rs:539`) with no login gate, so a lease can come. USB does not ask either (`piusb.rs`). `boot::services_up` stays false on this card, but by reading its callers none is on the path to `usb=1` or `net=1`.
- **Is `:: DESK: desktop armed` reached without the file manager?** Yes. `arm()` is called after the boot fixtures. The render task then sets the time (`main.rs:5628-5633`). The builder's boot without the file manager printed it (line 968) and four readbacks.
- A small gap: the probe counts from the first render pass after that line, about a quarter second later. No matter.
- **Orin and x86:** nothing they run has changed.

## 2. `UNAOS_QUARRY=` empty

- It turns the feature off. Both places in arroyo ask `[ -n "${UNAOS_QUARRY:-}" ]` (`arroyo:1944`, `:13089`), and empty fails that. The x86 builder asks `is_ok()` (`builder/src/main.rs:463`), where empty would arm it, but `kernel8` does not use that builder.
- No feature on the Pi line pulls it in. In `Cargo.toml` only `facet` and `deskcascade` do, and neither is on the line. The builder's feature banner for this card has no `quarry`.
- Without it the calls go to stubs that answer `false`. The boot step that opens it is cut out (`desktop_firmware.rs:412-421`). Nothing halts: the QEMU boot says `quarry=closed` and goes on.
- `quarry=0` counts `[quarry] navigate`, which only the file manager's own code prints. Right.

## 3. `seat.md`

**The build paste, as shell**

| Part | By reading |
|---|---|
| Quoting, line ends | Right. `! ` with a space is safe in an interactive shell |
| `set -a` and the subshell | The knobs stay inside. `UNAOS_QUARRY=` comes after the env file, so it wins |
| Build fails | The subshell fails, and the paste says STOP |
| Stale image | Cannot be copied: it needs this build's success, and the build deletes the old file first |
| A grep finds nothing | First grep: STOP. The two with `!`: go on. That is what is wanted |
| House form | `LC_ALL=C grep -a -o -F` in all three |
| Dirty tree | STOP. Untracked files are not counted |

- The text calls the `quarry` grep "the third", which is right.

**The playbook question.** The script asks for a playbook newer than the image, and says that `touch` "is not compliance". The paste does not do that. It writes the image's name, one real question and what to watch for. That is what the script asks for in words (`stage-pi4.sh:47`, `:61`). It does not defeat the check. A person must still read it, and `seat.md:31` says so.

**The MANIFEST line** has the file name first and `sha256=` with eight characters after it. That fits the pattern in `flash-pi4.sh:26`. It leaves out `fp=` and `embedded-verified=`, which the script's last words ask for. The flash tool does not read them.

## 4. `metal.md` against the tools

| Step | By reading |
|---|---|
| 1 | Same device as the script: `/dev/mmcblk0`, fixed. H33, H34 |
| 2 | Takes the newest probe image. No image: refused. No MANIFEST line: refused. The first line does show `(sha ……)` with eight characters |
| 4 | Right, also the first time |
| 5 | Right. H36 |
| 6 | Port and folder are the two arguments, in that order. It prints nothing when it holds the port |
| 7 | `raw.log` in that folder: true. The first text is `=== line-butler holds /dev/ttyACM0 @ …`: true |
| 9 | H37 |
| 10 | The four windows are on the builder's screenshot |
| 11 | Fifteen minutes give about fifteen lines; the table wants the last ten. They agree. H35 |
| 12 | H32 |
| 14 | Ctrl-C ends the recorder cleanly |
| 15 | The awk strings match `heapprobe.rs:46` and `:163-169` exactly, brackets and spaces too. On the builder's log it printed the four lines. On two boots joined, with the second cut short, it printed `NO READBACK IN THE LAST BOOT` |

- The task called the read command "step 16". It is step 15.
- **Can the command write the computer's own disk?** By reading, only if that disk were `mmcblk0`. The repo's notes show the host on `nvme` (`orin23/FLIGHT-PREP-render11.md:33`). I did not look at the machine's disks.

## 5. Safety on the real board

- **Heap.** 5,874 kB were free at the desktop in QEMU. The network rings take about 128 kB (`genet.rs:749`, `:799`). I did not add up what USB takes. Both are set up before or near the desktop, not minute by minute.
- For it: an earlier card with only 2,080 kB free ran 23 minutes in QEMU without a stop.
- Against it: the stops seen so far were one request of 4 MiB, whose caller was never traced (SR10722). Free memory in pieces can refuse that even with 5.8 MB free. Those stops came while typed tests ran, and this card has none.
- **My judgement:** a stop in the fifteen minutes is possible but not likely if the owner opens nothing. I cannot give a number.
- **What a stop does.** It prints `=== KERNEL PANIC ===` and the reason on serial, shows a stop screen, and halts all cores. It does not restart on the Pi. That is acceptable for a measuring boot.
- **Other disks.** The kernel can write to its own card and has no way to the computer's disks. The guide says to plug in only a keyboard and a mouse. No USB stick should be in the Pi; the guide does not ask for one.

## 6. H21 to H31, the wall, guarded files

| | State |
|---|---|
| H21 | Closed: fifteen minutes, last ten lines, same in `pi-queue.md` |
| H22 | Closed: new awk, and a new folder for each boot |
| H23 | Closed: steps 4 to 7. H32 is new, from step 7's window |
| H24 | Closed as far as QEMU can: the card's own feature set booted there |
| H25 | Closed, step 11 |
| H26 | Closed for USB. H39 is the same thing for the network |
| H27 | Closed: `user=` is gone |
| H28 | Closed in `seat.md:80` |
| H29 | Closed: `&&` from build to copy, clean tree |
| H30 | Closed: the gate now holds the body of `pick` and every call |
| H31 | Closed: both lines corrected |

**The wall.** Two lines in `kernelwall.registry`:

| Line | Right? |
|---|---|
| `mitem boot.rs::services_up` removed | Yes. Only the probe needed it. The three older users are in the frozen seed |
| `heapprobe.rs` 4574 to 4477 | Yes, it got smaller. LEDGER SR10729 has the same number |

The builder's `gates4.out` shows the wall gate at `red=1`; the later `kw.log` says `red=0`. I did not run it.

**Guarded files.** `player.rs`, `keymap.rs`, una-abi, `xhci/mod.rs`, quartzite, bandy and `video/text.rs` are not in the delta.

## Not read

- The working files of the clone, the capture folder, and whether a `PLAYBOOK-pi4.md` exists. I did list the names in `~/unaos-bench/flash/pi4`, which goes a little past the files I was given.
- This machine's disks and ports.
- `MANIFEST` beyond its last five lines.
- All of `LAWS.md` and `PLAYBOOK.md`: only the parts on cards, serial and staging.
- The USB driver's own memory use, and the caller of the 4 MiB request.
- The compiled image. The builder's logs only at the lines named here.
