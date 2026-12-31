# ROAD1: cold read of the first person's road

A = 505825219 (the card), B = 9db32bac6 (in progress). By reading only; nothing built or run. Lines are A's, kernel paths under
`unaos/crates/kernel/src/`. `users.rs`, `login.rs`, `lidsleep.rs`, `lock.rs` are the same file in both trees.

## Findings

**1. HIGH. Steps 5-6: the install refuses on his road, every time. A and B. READ.**
His password in the first-user form keys the running stick (`fs/users.rs:3300`, `:4062-4101`) and marks the root as opened with its key
(`fs/unafs.rs:4423-4430`). The write then refuses any keyed source that is not a SATA disk (`install/selfinstall.rs:235`, called at `:1724`; B `:281-295`).
He sees: the dry run gives a clean plan and a token (it never asks this, `:1551`), then "REFUSED - not-copyable (cannot be copied: the
system volume opens only with its key). Nothing was written." On the disk: nothing. No typed form avoids it: `--write` and
`--erase-stranger` ask the same (`:625`). Lifting the refusal alone is not enough: the copy is keyed too, so its check and its growth fail (`install/unafsmirror.rs:174`, `:186`).
So "24 words shown" (step 3) and "copy finished" (step 6) exclude each other. The `test-install` legs do not see it: no LOGIN, no
LUMEN, so their source is never keyed. `test-road beside` has his knobs and should be RED here. If it is green, I am wrong
somewhere; the two lines to look for in its first log are `[keyboot] root keyed` and `beside REFUSED reason=not-copyable`.
Cure: carry the open root's key into the copy's check and growth, and ask `foreseen` in the dry run.

*Findings 2, 5, 7 and 8 matter on the internal disk only once 1 is cured.*

**2. HIGH. Slip d: the 24 words open the disk but not the computer. A and B. READ.**
After the words he gets the ordinary sign-in, which wants the same forgotten password ("Login failed", `video/login.rs:1293-1315`). I found no
reset by words: `rewrap_password` takes only the old password (`fs/users.rs:4142`), and only an administrator resets others (`:2314`); he is the only one.
On the disk: all intact, out of his reach. `test-road later words` passes because it then types the password it knows.
Cure: an unlock by words leads to "choose a new password".

**3. HIGH. Step 7: without the stick, a PC most likely starts the other OS. READ on our side; the firmware PARTLY (not in the tree).**
The installer writes only `EFI/BOOT/BOOTX64.EFI` on a second EFI partition; I found no code that sets a firmware boot entry. The only words are "reboot holding Option and pick EFI Boot"
(`selfinstall.rs:1795`): right for a Mac, useless on another laptop. The `test-install` stand-in has "nothing at the fallback path: the firmware
is to start OUR loader here" (comment above `install_ssd_stranger`, `unaos/arroyo`), so no lane asks this. On the disk: a good install he may think failed.

**4. MEDIUM. Step 3: the words are shown once, and a cut or an early Enter loses them. A and B. READ.**
The key slot is written before the words are drawn (`users.rs:4091-4095`), and the words live only in memory. Enter continues after a short dwell (`login.rs:4359`).
Power lost there: the next start says "This disk is locked", the password works, nobody mentions the words, nothing shows new ones. Power
lost a step earlier (account saved, slot not): the disk stays unkeyed for good and he is not told (`users.rs:4066-4094` speak only on the serial line).

**5. MEDIUM. Step 6: the screen stands still for the whole copy. A only; B adds progress text. READ.**
The typed install runs on the task that draws (`drivers/diskcmd.rs:452-454`). The whole volume is copied, at least 4096 MiB, off a USB stick. A
prints one line ("copied from ...") and then only on serial. It looks like a hang and invites the power button, which is slip c.

**6. MEDIUM. Slip f: skipping the dry run puts the whole-disk erase command on his screen. A and B. READ.**
`install ssd --write` refuses his disk, then prints the beside line and, right below, the ready-made `--erase-stranger ERASE-<port>-<sectors>`
(`selfinstall.rs:510-515`). Typed as shown it erases the other OS with no second question. Today finding 1 stops it; curing 1 arms it.

**7. LOW. Slip a, stick left in.** The new EFI partition has its own serial (`install/clone.rs`, `plan`), so the loader's disk is told apart
(`fs/bootdisk.rs:3051-3067`). But an installed internal volume is ALWAYS the root and holds the accounts, even when the stick started
(`bootdisk.rs:1308`, `install/ahciroot.rs:86`). Password, words and accounts are the same on both, and no screen names the disk: he can believe he runs from the
internal disk while kernel and `/boot` are the stick's. Today, after refusal 1, steps 8-11 also all "work", from the stick. READ.

**8. LOW. Slip c with a fresh stick. A only; B has the guard (`fs/unafs.rs:8675`).** His own stick has accounts, so the half copy is never asked. A stick
without accounts reads them off the half-copied volume (`users.rs:5529`, `unafs.rs:8651`): no "unfinished" question there in A. READ.

**9. LOW. Slip d, a mistyped word:** "Wrong password or recovery key", the same as for a wrong password (`login.rs:3406`), although the code knows it was a typing
error. The words stay, only the tail shows, only Backspace edits. Wrong passwords: no limit, no lockout. READ.

**Followed and found sound (READ).** *Slip c:* a mark stands in the new start sector until the last write, one sector (`selfinstall.rs:393-416`). Cut
anywhere before it, the new partition does not start, the other OS's table entries stand, and the same command reuses the same two partitions.
*Slip b:* after success "beside-present", nothing written; after a failure it runs again. *Slip g:* the first sector of the disk and the old partitions lie outside every write grant.

**Could not be followed.** *Slip e:* closing the lid never suspends, it darkens and locks (`lidsleep.rs:191`); the lid is polled by the drawing task, busy during the
copy, so I expect nothing until the copy ends, then a lock over the result. PARTLY READ: the task that runs the poll I took from its call site. *Slip g:* what the
other OS offers to do with an unknown partition, or an EFI partition without a file system after a cut, is not in this tree. *Built-in keyboard and
trackpad:* USB and i8042 drivers exist; I found none for Apple's SPI keyboard, which some 2015 MacBooks have. There, step 2 needs a USB keyboard. Which laptop is it?

## Table

**Knobs.** His line = `image-line.env` (53 names) + BOOTLIST=0.

| Lane | On in his line, off in the lane | On in the lane, off in his |
|---|---|---|
| `test-install`, disk legs | everything but WC, AHCI, AHCI_WRITE, AHCIROOT, UNAFS; above all **LOGIN, LUMEN**, WITNESS, INSTALLDEMO, LIDSLEEP | QEMU_FULL, BOOT_DISK(_USB), NOSTORAGE (host side) |
| `test-install`, partition leg | nearly all; has WC, AHCI, INSTALLDEMO | **INSTGUI**, PART_DISK, TESTS_AT_BOOT, CENSUS |
| `test-road` | the Wi-Fi files; the toolchain on the card is stubbed (his volume may be larger) | TESTF=0 |
| `twoboot [--card]` | WIFI_FW_PATH; installs nothing, system disk is SATA, not USB | USBSERIAL |
| `test-zenbook` | the AHCI, KEPLER, IVB, BT, WIFI2-10 families, SMC, LIDSLEEP; installs nothing | NVME, MT7925 files, CENSUS, USBSERIAL |

No lane has: his firmware, his disk's real table, a slow stick, a built-in keyboard, a lid.

**Branches his road or slips take.** "No" = I found no lane that takes his answer.

| Question in the code | His answer | Taken in a lane? |
|---|---|---|
| Source keyed? `selfinstall.rs:235` | yes: refused | `test-road beside` only, which expects the opposite |
| Copy opens without a key? `unafsmirror.rs:174` | no | No |
| Root key probe `unafs.rs:7896` | first start unkeyed, later keyed | yes: `twoboot --card`, `test-road` |
| Unlock with a wrong password, `login.rs:3406` | refused, asked again | No (only `tests keyboot`, on a volume in memory) |
| Unlock with a mistyped word | refused, words kept | No |
| Words, then sign-in without the password | stuck | No |
| Power lost between account and key slot, or on the words screen | unkeyed, or words lost | No |
| Which disk started, both present `bootdisk.rs:3057` | by serial | yes: `test-road later stick\|disk` (needs a finished `beside`) |
| Accounts on a half-copied disk `users.rs:5529` | asked by a fresh stick only | No |
| Unfinished install found `selfinstall.rs:1452` | yes, after a cut | yes, unkeyed, cut right after the table edit; never deep in the copy |
| Install typed again after success `selfinstall.rs:1699` | "beside-present" | No |
| `--write` on a stranger's disk `:510` | refused, erase line shown | yes: `test-install` beside; the erase line itself: No |
| Start file at the fallback path of the other OS's partition | likely there on a PC | No (left out on purpose) |
| Lid closed during a copy | see above | No |
