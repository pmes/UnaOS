# One test boot of the Pi 4

**Why.** UnaOS on the Pi works with a small piece of memory. We want to give it a larger one. First we must know that nothing
else in the board writes there. This boot looks once a minute and writes the answer to the serial line.

**This card is for this test only.** Do not install from it. Do not use it for daily work.

You need the Pi, its card, a USB keyboard, a USB mouse, a network cable to your router, and the serial probe on the computer
that records. It takes about 40 minutes. Paste each command as it stands. If you do not see what is written, stop and tell the seat.

## Write the card

1. Put the Pi's card in the computer.

       lsblk -o NAME,SIZE,LABEL,MOUNTPOINTS /dev/mmcblk0

   *You will see* one card. Its size must be the Pi card's, and no label may be `UNAOS-ORIN`.
2. Write the card. **This erases all of it.**

       ~/unaos-bench/tools/flash-pi4.sh "$(ls -t ~/unaos-bench/flash/pi4/UnaOS-pi4-heapprobe-*.img | head -1)"

   *You will see* `FLASH VERIFIED` at the end.
3. Put the card in the Pi. Leave the Pi without power.

## Start the recording

4. Put the last recording aside.

       cd ~/unaos-bench/capture && if [ -e pi4-heapprobe ]; then mv -v pi4-heapprobe pi4-heapprobe-until-$(date +%Y%m%dT%H%M%S); fi

   *You will see* one line about a renamed folder, or nothing the first time.
5. Plug the serial probe into the computer and the Pi. Check that nobody else is listening.

       ls /dev/ttyACM0 && lsof /dev/ttyACM0

   *You will see* only `/dev/ttyACM0`. More lines mean that something else holds it.
6. Start the recording. Leave this window open until step 15.

       python3 ~/unaos-bench/tools/line-butler.py /dev/ttyACM0 ~/unaos-bench/capture/pi4-heapprobe

   *You will see* nothing: it just waits. If the prompt comes back, it is not recording.
7. Open a second window and watch the recording there.

       tail -f ~/unaos-bench/capture/pi4-heapprobe/raw.log

   *You will see* `=== line-butler holds /dev/ttyACM0 @ …`. That line means it is recording.

## Boot

8. Plug the keyboard, the mouse and the network cable into the Pi. Later is too late for the cable. Leave all three in.
9. Switch the Pi on.
   *You will see* new lines in the second window within a minute, the first ones starting with `MESS:`. If none come, pull the
   power and tell the seat.
10. Wait, and touch nothing.
    *You will see* boot text, then a desktop with several windows that opened by themselves: Console, Quarry, Shell, 3D, Pulse.
    If that has not come after 15 minutes, go to step 14.
11. If the screen asks you to make an account, make one: any name, any password, but not one you use elsewhere.
    *You will see*, most likely, no such question. That is normal on the Pi today.
12. Look at the clock. For **fifteen minutes** from now, move the pointer a little about once a minute. Open nothing and close
    nothing: memory is very short on this boot.
    *You will see* the pointer stop for up to a second each minute. That is expected: it is the test reading memory.
13. Look at the second window.
    *You will see* a line with `[heapprobe] readback` for each minute.
14. Pull the Pi's power. The card may be left in any state.
15. Press Ctrl-C in both windows.

## Read the answer

16. Show the lines of this boot.

        LC_ALL=C awk 'index($0,"[heapprobe] image end="){n=0} index($0,"[heapprobe] readback"){a[n++]=$0} END{for(i=0;i<n;i++)print a[i]; if(!n)print "NO READBACK IN THE LAST BOOT"}' ~/unaos-bench/capture/pi4-heapprobe/raw.log

    *You will see* about fifteen lines or more. Look at the **last ten**.

- **All ten say `UNCHANGED`, and none says `WEAK`: good.** Nothing wrote there. The larger memory may go ahead. Tell the seat.
- **All ten say `UNCHANGED`, but some say `WEAK`: something was missing.** The end of the line names it. Put it right and do it all again from step 1:
  - `no-usb-device-in-use`: plug the keyboard and mouse in before power-on, in other sockets. If only one line of the ten says
    this, it does not matter: count it as good.
  - `no-network-lease`: check the cable and the router, before power-on.
- **Any line says `CHANGED`: stop.** Something else uses that memory. Leave the Pi off. Send that line to the seat.
- **Anything else** (`OURS`, `SKIP`, `NO READBACK`, fewer than ten lines, or the Pi stopped by itself): no answer yet. Tell the
  seat before you try again.

Keep the folder `~/unaos-bench/capture/pi4-heapprobe`. Before the Pi is used again, write a normal image to the card.
