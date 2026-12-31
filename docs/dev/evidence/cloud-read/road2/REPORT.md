# road2: his road read end to end (cold, by reading only)

Trees: S = 505825219 (the card), N = 9db32bac6 (in progress). Line numbers are S unless marked N. Paths are under `unaos/crates/kernel/src/` unless they start with `unaos/` or `docs/`. Nothing was built or run.

**Short answer: by reading, the road stops at step 5 on both trees. The install refuses, nothing is written, and steps 7 to 11 cannot be reached.**

## Findings

**HIGH 1. The install refuses the stick he has just set up (step 5). READ, S and N.** The first-user form keys the stick's system volume (fs/users.rs:4062, called on his line: LOGIN, UNAFS, LUMEN on, KEYBOOT_DEFER off) and marks it unlocked (fs/unafs.rs:4423, 4145). `foreseen` refuses whenever that mark is set (install/selfinstall.rs:235; N :287).
- SEES: `install ssd --write --beside: REFUSED — not-copyable (cannot be copied: the system volume opens only with its key). Nothing was written.` The dry run a moment earlier printed exactly that command as the thing to type (:1569); it never asks `foreseen`.
- DOES: types it again, restarts and unlocks, tries his 24 words. There is nowhere to give a key, and every later start of that stick unlocks the volume and gets the same refusal. COST: no install; nothing lost.
- WHY GREEN: the `test-install` SSD legs are built without LOGIN or LUMEN, so their volume has no key. Only `test-road` has LOGIN and the install together; by reading it must end in FAIL at `beside REFUSED`. Look at its boot-1 log. `docs/dev/OS/10_INSTALL/FLIGHT35-INSTALL.md` §0.3 lets him write on `test-install` green alone.
- CURE: let the copy carry the open volume's key. Removing the guard alone is not enough: the check mounts the copy with no key and fails (install/unafsmirror.rs:174, 186), ending `NOT trustworthy`.

**HIGH 2. Behind HIGH 1: the screen is dead for the whole copy (step 6, slips c and e). READ, S; changed in N.** `install` is not on the shell task's list (shelltask.rs:38), so it runs on the task that draws (drivers/diskcmd.rs:452 says so). At least 4096 MiB is copied from the stick, then checked. Progress goes to the serial wire only, every eighth (install/unafsmirror.rs `clone_span`).
- SEES: a frozen desktop, pointer and clock; no words, no bar. The lid and power-key polls run from that same task's service pass, so by reading closing the lid does nothing either (PARTLY READ: call chain followed to bootpace.rs:343, not into the hardware). DOES: holds the power key. COST: a half copy, which is recoverable (see "Held up"). How long: not measurable by reading; the arroyo comment says about 15 minutes in the emulator.
- N moves it to the shell task and prints `Copying the system: X of Y MB`. CURE: take N's change with the cure for HIGH 1, not after it.

**MED 3. The erase command is handed to him ready to copy. READ, S.** `install ssd --write` without `--beside` is refused, then prints two lines of the same shape: the beside command, and `to ERASE the WHOLE disk instead (every OS and file on it is lost): install ssd --write --erase-stranger ERASE-<port>-<sectors>` (selfinstall.rs:514-515). One wrong line copied, no second question. Today HIGH 1's guard also stops it before any write (:625); **curing HIGH 1 arms it.** CURE: do not print the erase token on his line.

**MED 4. The way to start the installed disk is said once, in a last line. READ.** `— reboot holding Option and pick EFI Boot` (:1791). Nothing sets the startup disk (FLIGHT35 §8). A plain restart should bring back the other OS; he concludes the install failed. With the stick in, the picker may show two entries named EFI Boot. CURE: a screen that stays, saying which one.

**MED 5. The 24 words open the disk but not his account. PARTLY READ** (unlock, login and passwd followed; I found no reset, but did not read every settings page). They are shown once (`Write these 24 words down. They are shown once.`, video/login.rs:3516). One Enter after 2 seconds passes them (:4328); nothing asks whether he wrote them; if he loses power there, they are gone. After unlocking by words, `Log in to UnaOS` still wants the password, and changing it needs an open session (fs/users.rs:2314). COST: password forgotten, the only administrator is shut out with the right words in hand.

**MED 6. Second install after a success: three different refusals, one impossible. READ.** Same session: `beside-present (a UnaFS partition is already on this disk)`. Stick started again: `grant-slot-held (port 0 kind=…)` (:1687); plain form: `the SSD's UnaFS is the running root; boot without it to reinstall` (:504), about a disk inside the laptop. CURE: one sentence, "UnaOS is already installed on this disk".

**MED 7. Stick left in at the restart: nothing says which disk he is on. READ.** Whichever is started, the internal volume is taken as the root first (fs/unafs.rs:727, 3846), so lock form and accounts are the internal disk's; `/boot` follows the volume the loader came from (fs/bootdisk.rs:3057). The form is the same in both cases. He can believe he runs from the internal disk while the kernel is the stick's; pulling the stick then takes `/boot` away.

**MED 8. "verified" and "byte-identical" say more than was checked. READ, S.** `verified n/n` counts start-partition files; the system volume is checked for structure only, not read back (N reads it back). `byte-identical` compares sector 0 and the first 4 KiB of each partition (:1649). The write grants do keep every write out of those partitions, so the claim is probably true, but not measured.

**LOW 9.** The dry run speaks in sectors, slots and `UNAOS_AHCIROOT build`; the refusals say `token-mismatch`, `grant-slot-held`.
**LOW 10. The line is written for another machine:** its last note says `rmbp12:2012`; his is a 2015. The Kepler, IVB and GMUX knobs may match nothing he has, and the compositor's start on x86 is tied to the Kepler takeover (CLAUDE.md, Builds). Whether his panel, keyboard and trackpad come up is NOT FOLLOWED: ask before the sitting.
**LOW 11. N only:** `install ssd --write … --fixture slow|reset|name|flip` compiles under WITNESS, which is on his line: a fault injector on his image.
**LOW 12.** FLIGHT35 §8 still says a start without the card is owed; the code now picks the loader's own FAT volume (fs/fat.rs:2042). The sheet he reads is stale.

**Held up, by reading.** One-character slips (wrong port, wrong count, `--beside` missing before the token) all end in a refusal or the usage line; none writes over the other OS. Power cut: the start sector is written last, a half copy does not start and is not taken as the root (install/ahciroot.rs:70), and typing the install again reuses its two partitions. Wrong password: `Wrong password or recovery key`, no limit, words stay for correction, capitals and four-letter forms accepted. Skipping the dry run costs nothing: the token is still needed.

**Could not follow:** firmware picker behaviour; real copy time; what macOS or Windows says about the unknown partition (UnaOS changes only the two partition tables and free space, but another OS may offer to initialise it: tell him to decline); `install <disk> <slot>` past its administrator check; heap room for the start-partition snapshot (caps 128 MiB a file, 160 total; the packed source alone is 84 MB at S).

<div style="page-break-after: always"></div>

## Knobs: his line against the lanes

| knob or condition | his line | lanes |
|---|---|---|
| LOGIN + LUMEN **with** an SSD install (a keyed volume being copied) | on | `test-road` only; off in every `test-install` SSD leg |
| BOOTLIST=0 | set | `test-road` only |
| WIFI_FW_PATH (firmware files on the card), real SELFBUILD payload | on | removed or stubbed in `test-road` and `twoboot` |
| WITNESS and all other knobs of the line, with an install | on | `test-road` only; the `test-install` SSD legs unset WITNESS and INSTALLDEMO and set only WC, AHCI, AHCI_WRITE, AHCIROOT, UNAFS |
| KEPLER*, IVB*, GMUX_IGD, BEAM, SMC, LIDSLEEP, BT, BTC, A2DP, WIFI*, NOASPM | on | compiled by `foldleg`, `twoboot`, `test-road`; none has the device, so not exercised |
| INSTTYPIST, INSTGUI, QEMU_FULL, BOOT_DISK_USB, NOSTORAGE | off | on in `test-install` legs |
| USBSERIAL | off | on in `twoboot`, `test-zenbook` |
| CENSUS, TESTS_AT_BOOT | off | on in other lanes, not in the install road |

No lane does: lid, wrong password, second install or power cut on a keyed volume, a real keyboard or trackpad, the firmware picker, the other OS started afterwards.

## The road

| step | what he sees | on which disk | knob |
|---|---|---|---|
| 1 start from stick | splash, then the form | nothing new | BOOTLIST=0 |
| 2 first user | `Create your administrator account`; Name, Password, Retype; `Enter or Create   Tab switches` | stick: account, and the volume is keyed | LOGIN, LUMEN |
| 3 words | `Your recovery key` … `Anyone with these words can open this disk.` Continue | stick: key slot; the words nowhere | LOGIN |
| 4 desktop | desktop | stick only | WC, KEPLER* |
| 5a dry run | `install ssd (dry run, nothing written): …`, the plan, `to install it (…): install ssd --write --beside BESIDE-<port>-<sectors>` | nothing | AHCI, INSTALLDEMO |
| 5b install | **`REFUSED — not-copyable (cannot be copied: the system volume opens only with its key). Nothing was written.`** | nothing. **ROAD ENDS** | LOGIN with AHCIROOT |
| 6 copy (if 5b is cured) | `install ssd: …copied from…`, frozen screen (S), then the `files verified … reboot holding Option and pick EFI Boot` line | internal: tables, start files, volume; start sector last | AHCI_WRITE |
| 7 restart, no stick | without Option, probably the other OS | nothing | none |
| 8 locked | `This disk is locked`, `Type your password to start UnaOS`, `Enter unlocks   Tab: recovery key` | nothing | UNAFS |
| 9 password | `Unlocking the disk...`; wrong: `Wrong password or recovery key` | nothing | none |
| 10 sign in | `Log in to UnaOS` (the same password a second time) | internal | LOGIN |
| 11 desktop | desktop; nothing says it is the internal disk | internal | WC |

Steps 6 to 11 are read as they would be if 5b passed and the key slot were copied with the volume: the copied disk would then open with the same password and the same 24 words as the stick.
