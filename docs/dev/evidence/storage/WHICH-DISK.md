# Which disk this computer runs from: the words asked for (nothing here is built)

The person starts from a stick or from the internal disk, and both can hold the same system. Today one dialog says it after sign-in
and names no disk; the unlock screen says nothing.

1. The unlock screen and the sign-in screen carry one small line at the foot: "Started from the USB stick" / "Started from the SD card"
   / "Started from the internal disk".
2. The line is there only when another disk in the computer has UnaOS as well.
3. The "Two disks with UnaOS" dialog names the disk in its second line, in the same words.
4. About shows the same line always.
5. The words come from the disk the system volume is on, not from what the loader said.

## Sentences asked for, not shown

- When the start disk did not come and the system on the internal disk is used (the dialog, title "Two disks with UnaOS"):
  "The disk this computer started from did not answer. / UnaOS is running from the internal disk instead."
  Today nothing is said in that case; the "Two disks" dialog does not come up, because its words would say the opposite.
- A second install beside another system, in place of "This version cannot install it a second time next to another system.":
  "UnaOS is already installed on this disk. To install it again, delete the partitions UNAOS-ESP and UNAOS-UNAFS in the other system,
  then install again. Every file in that UnaOS is lost."
  The same on the internal disk's own session, so that neither sends the person to a refusal.
  The two names are partition names in the table. `diskutil list` in macOS's Terminal is expected to show them. Disk Utility's window
  shows volume names and normally hides a start partition, so the names may not be there. Not looked at on a Mac.
- Restart, Shut Down, Log Out during an install. They are refused now with a sentence that already exists ("The install cannot be
  stopped halfway. It goes on."). If it is to ask instead: "An install is running. If you stop now, the disk cannot start until the
  install is run again." with "Cancel" and the verb.
