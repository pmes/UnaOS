# road2: his road read end to end (cold, by reading only)

Trees: S = 505825219 (the card), N = 9db32bac6 (in progress). Line numbers are S unless marked N. Paths are under `unaos/crates/kernel/src/` unless they start with `unaos/` or `docs/`. Nothing was built or run.

**Short answer: by reading, the road stops at step 5 on both trees. The install refuses, nothing is written, and steps 7 to 11 cannot be reached.**

## Findings

**HIGH 1. The install refuses the stick he has just set up (step 5). READ, S and N.** The first-user form keys the stick's system volume (fs/users.rs:4062) and marks it unlocked (fs/unafs.rs:4423, 4145); `foreseen` refuses whenever that mark is set (install/selfinstall.rs:235; N :287).
SEES: `install ssd --write --beside: REFUSED — not-copyable (cannot be copied: the system volume opens only with its key). Nothing was written.` The dry run had just printed that very command to type (:1569). DOES: types it again, restarts, tries his 24 words; there is nowhere to give a key, and every later start of that stick refuses the same way. COST: no install; nothing lost.
WHY GREEN: the `test-install` SSD legs are built without LOGIN, so their volume has no key. Only `test-road` joins LOGIN and install; by reading it must FAIL at `beside REFUSED`: look at its boot-1 log. FLIGHT35-INSTALL.md §0.3 allows the write on `test-install` green alone. CURE: carry the open volume's key into the copy's check; removing the guard alone still fails (install/unafsmirror.rs:174, 186).

**HIGH 2. Behind HIGH 1: a dead screen for the whole copy (step 6, slips c, e). READ, S; changed in N.** `install` runs on the task that draws (shelltask.rs:38; drivers/diskcmd.rs:452). At least 4096 MiB is copied; progress goes to the serial wire only.
SEES: frozen desktop, pointer and clock, no words. By reading the lid does nothing either (PARTLY READ: chain followed to bootpace.rs:343). DOES: holds the power key. COST: a half copy, recoverable. N moves it to the shell task and prints `Copying the system: X of Y MB`. CURE: N's change must land with the cure of HIGH 1, not after.

**MED 3. The erase command is handed to him ready to copy. READ, S.** `install ssd --write` without `--beside` is refused, then prints the beside command and, next line, `to ERASE the WHOLE disk instead (every OS and file on it is lost): install ssd --write --erase-stranger ERASE-<port>-<sectors>` (:514-515). No second question. HIGH 1's guard stops it today (:625); **curing HIGH 1 arms it.** CURE: do not print that token on his line.

**MED 4. How to start the installed disk is said once, in a last line. READ.** `— reboot holding Option and pick EFI Boot` (:1791); no startup disk is set. A plain restart probably brings back the other OS, and he concludes the install failed. CURE: a screen that stays.

**MED 5. The 24 words open the disk but not his account. PARTLY READ** (no reset found; not every settings page read). Shown once (video/login.rs:3516); one Enter after 2 seconds passes them (:4328) and nothing asks whether he has them. After unlocking by words, `Log in to UnaOS` still wants the password. COST: password forgotten, the only administrator is shut out holding the right words.

**MED 6. A second install after a success gives three different refusals. READ.** `beside-present (…)`; from the stick `grant-slot-held (port …)` (:1687); plain form `the SSD's UnaFS is the running root; boot without it to reinstall` (:504), about a disk inside the laptop. CURE: "UnaOS is already installed on this disk".

**MED 7. Stick left in: nothing says which disk he is on. READ.** The internal volume is taken as root first (fs/unafs.rs:727, 3846), so lock form and accounts are the internal disk's; `/boot` follows the loader's volume (fs/bootdisk.rs:3057). He may run the stick's kernel believing otherwise, and pull it.

**MED 8. "verified" and "byte-identical" claim more than was checked. READ, S.** `verified n/n` counts start files only (N reads the volume back); `byte-identical` compares sector 0 and each partition's first 4 KiB (:1649). The write grants do keep writes out of the rest.

**LOW 9.** The line's last note says `rmbp12:2012`; his laptop is a 2015. Its Kepler, IVB and GMUX knobs may match nothing he has. Whether his panel and keyboard come up: NOT FOLLOWED; ask before the sitting. **LOW 10.** N only: `--fixture slow|reset|name|flip` (N :904), a fault injector, is under WITNESS, which his line carries. **LOW 11.** Dry run and refusals speak in sectors, slots, `UNAOS_AHCIROOT build`, `token-mismatch`. **LOW 12.** FLIGHT35 §8 still calls the start without the card owed; fs/fat.rs:2042 now handles it.

**Held up, by reading.** One-character slips (port, count, `--beside` missing) all end in a refusal or the usage line; none writes over the other OS. Power cut: the start sector is written last, a half copy is not taken as root (install/ahciroot.rs:70), and the same command reuses its partitions. Wrong password or words: `Wrong password or recovery key`, no limit, words stay for correction.

**Could not follow:** the firmware picker; real copy time (arroyo's comment: about 15 minutes in the emulator); what the other OS says of the unknown partition (UnaOS changes only the partition tables and free space, but tell him to decline any offer to initialise or repair); `install <disk> <slot>` past its administrator check; heap room for the start-files snapshot (caps 128 MiB a file, 160 total; the packed source alone is 84 MB at S).

<div style="page-break-after: always"></div>

## Knobs: his line against the lanes

| knob or condition | his line | lanes |
|---|---|---|
| LOGIN + LUMEN **with** an SSD install (a keyed volume being copied) | on | `test-road` only; off in every `test-install` SSD leg |
| BOOTLIST=0 | set | `test-road` only |
| WIFI_FW_PATH (firmware files on the card), real SELFBUILD payload | on | removed or stubbed in `test-road` and `twoboot` |
| WITNESS and all other knobs of the line, with an install | on | `test-road` only; the `test-install` SSD legs unset WITNESS and set only WC, AHCI, AHCI_WRITE, AHCIROOT (which brings UNAFS and INSTALLDEMO) |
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
