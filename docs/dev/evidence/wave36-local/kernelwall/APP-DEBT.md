# What is in the kernel that is not kernel business (2026-12-14, Round 5)

The record of GATE-KERNELWALL's seed (SR10264, R142). Measured at base 99a98dab6, in bytes of code (comments and
whitespace removed): the kernel has 443 source files (11,842,967 bytes) and 47 direct dependencies. 286 of those files
(8,790,465 bytes; 113 of them mixed) and 25 of those dependencies are application code, or hold some: they belong, in
whole or in part, in programs that run outside the kernel. 157 files (3,052,502 bytes) are kernel business.

The class of every row is the seat's engineering call, by this rule. **Kernel:** memory, scheduling, IPC and the
bus, the syscall boundary, device drivers and their protocol state machines, filesystems and the block layer, the
network stack the kernel serves sockets from, enforcing who a process is and what it may open, the compositor's device
side (scan-out, surface memory, input delivery to the focused window), boot and panic paths with the boot console's
font, and self-tests of those things. **Not kernel:** anything that decides how the desktop looks or behaves, any app
or app-like face, media decoding and encoding, colour management beyond scan-out, preference and account stores and
their formats, file-type and app-association tables, device profiles that are services, and test fixtures that
exercise apps. A file that mixes both is not kernel, and the split is owed: its kernel half stays.

**The mention rule (Round 5).** A file once judged kernel that names an application module or crate in its code is
mixed, unless every such name is of a mixed file (the device side handing off to the kernel half). That moved 94 files,
among them the kernel lock (sync.rs, which names video/lag.rs once), the block layer, the VFS and FAT, the xHCI and
EHCI drivers, the boot console, the x86 and aarch64 schedulers, the Linux personality's system calls, and the video
surface. Each owner below is the group such a file names most. A moved file's kernel half stays when it is split; until
then its size only goes down like every other APP-DEBT file, its mentions of app code only go down (Round 6), and a
kernel file may name only those of its items that carry an `mitem ... kernel` row (240 of the 254 items kernel files
named at the seed; the other 14 are app items, named only from the files that named them then). A fix to app code a
mixed file already holds lands on a `repair` row (Round 7).

One row per owner: the program that should hold this code. "Owed program" means no such program exists yet.
Bytes are each group's ceiling in the gate's registry (`unaos/scripts/kernelwall.registry`); a ceiling only goes down.

| Owner | Files | Mixed | Bytes | Three biggest files | What it is | Ring-3 owner |
|---|---:|---:|---:|---|---|---|
| DESKTOP | 117 | 50 | 4,855,175 | arch/x86_64/syscall.rs 581,647 · arch/aarch64/syscall.rs 483,015 · video/wm.rs 436,693 | Windows, dock, menu bar, login screen, the look and the fonts beyond the boot console | owed program: a desktop shell and window server |
| MIDDEN | 32 | 21 | 641,760 | shell.rs 169,202 · fs/fat.rs 104,880 · fs/vfs.rs 67,749 | The command shell and its commands | Midden |
| MATRIX | 26 | 2 | 575,185 | fs/unafs.rs 120,979 · video/quarry/live.rs 93,386 · video/quarry/ops.rs 38,115 | The file manager, the trash, file types and which program opens what | Matrix (Quarry) |
| PRINCIPIA | 20 | 9 | 503,931 | video/settings.rs 182,909 · prefs.rs 66,484 · drivers/dwi2c.rs 54,331 | The Settings window and the preference store | Principia |
| INSTALLER | 18 | 4 | 341,290 | arch/aarch64/sdmmc_tegra.rs 69,163 · fs/bootdisk.rs 43,449 · install/selfinstall.rs 39,883 | The installer and the self-updater | the installer |
| TESTS | 8 | 8 | 321,354 | tests.rs 282,949 · selftest.rs 17,760 · tests_watch.rs 7,441 | The test suite run as a kernel command, mostly app fixtures | owed program: a test runner |
| STRIA | 6 | 0 | 267,258 | video/vplay.rs 120,986 · video/player.rs 68,660 · drivers/hda_play.rs 51,226 | The media player and the video editor, with eight media crates | Stria (hard: may only shrink) |
| COMSCAN | 8 | 2 | 261,540 | drivers/block.rs 93,873 · drivers/xhci/ptp.rs 49,861 · drivers/xhci/mtp.rs 31,859 | Camera and phone file transfer, Bluetooth audio profiles, and an SBC audio encoder (14,520 bytes more, compiled in from libs/media/sbc_core) | Comscan |
| HOLOCRON | 7 | 4 | 250,586 | fs/users.rs 100,292 · drivers/ehci/bthid.rs 71,445 · keyring.rs 29,208 | The keyring and the user account records | Holocron |
| ZIRCON | 5 | 3 | 173,373 | arch/aarch64/genet.rs 114,754 · smolnet.rs 44,192 · net_tick.rs 6,577 | Setting the clock from the network | Zircon |
| SONDE | 4 | 3 | 126,790 | drivers/uvc.rs 57,735 · drivers/xhci/isoch.rs 32,049 · sonde.rs 21,850 | A test fixture for the Sonde probe | Sonde |
| AULE | 13 | 2 | 100,970 | arch/x86_64/linuxabi/mod.rs 25,255 · selfhost/extract.rs 19,740 · arch/x86_64/linuxabi/proc.rs 10,887 | Self-build fixtures and dynamic linking done in the kernel | Aule |
| FACET | 3 | 0 | 66,479 | video/facet.rs 42,769 · video/facet_raw.rs 12,442 · video/facet_anim.rs 11,268 | The image viewer and the image decoders | Facet |
| TABULA | 4 | 0 | 52,637 | video/textedit.rs 17,484 · unaapp.rs 16,257 · video/fileview.rs 13,495 | The text viewer and editor | Tabula |
| NET | 2 | 1 | 45,573 | net_phy.rs 41,900 · net_dns.rs 3,673 | Looking up names (DNS) | owed program: a name resolver |
| PULSE | 3 | 0 | 39,248 | video/perfhud.rs 15,365 · video/activity.rs 12,787 · video/pulsewin.rs 11,096 | The activity and load windows | Pulse |
| LUMEN | 2 | 1 | 38,585 | arch/x86_64/interrupts.rs 22,644 · lumen.rs 15,941 | A test fixture for Lumen | Lumen |
| CAMERA | 1 | 1 | 28,020 | drivers/xhci/uvc.rs 28,020 | The camera picture decoded and shown in a window | owed program: a camera viewer |
| SOUND | 1 | 1 | 24,249 | audio/mixer.rs 24,249 | Mixing every program's sound into the speaker | owed program: a sound server |
| MICA | 1 | 0 | 20,727 | fs/jobs.rs 20,727 | The jobs records | Mica |
| VUG | 1 | 0 | 17,424 | rast_demo.rs 17,424 | A spinning-cube 3D demo | Vug |
| VEIN | 2 | 1 | 14,195 | selfdiag.rs 9,931 · bootwit.rs 4,264 | The installer's self-diagnosis | Vein |
| GEODE | 1 | 0 | 13,056 | fs/geodew.rs 13,056 | The .geode archive writer | Geode |
| AETHER | 1 | 0 | 11,060 | aether.rs 11,060 | A test fixture for Aether | Aether |

The 25 dependencies by owner: DESKTOP font_core palette_core · MIDDEN midden_core · MATRIX trash_core type_core type_registry_core · PRINCIPIA prefs_core · STRIA audio_core av1_core demux_core h264_core h264enc_core timeline_core vp8_core yuv_core · HOLOCRON holocron_core · SONDE probe_core · AULE ldso_core · FACET icc_core pixel_core · MICA jobs_core · VUG rast · VEIN diag_core vein_core · GEODE geode_core (and through pixel_core, raw_core and svg_core).

The 94 files the mention rule moved: arch/aarch64/ga10b_fw.rs (MIDDEN), arch/aarch64/ga10b_ignite.rs (MIDDEN), arch/aarch64/genet.rs (ZIRCON), arch/aarch64/sched.rs (DESKTOP), arch/aarch64/sdmmc_tegra.rs (INSTALLER), arch/x86_64/clockcore.rs (PRINCIPIA), arch/x86_64/elf.rs (MIDDEN), arch/x86_64/interrupts.rs (LUMEN), arch/x86_64/linuxabi/exec.rs (MIDDEN), arch/x86_64/linuxabi/mod.rs (AULE), arch/x86_64/linuxabi/proc.rs (AULE), arch/x86_64/linuxabi/sys.rs (MIDDEN), arch/x86_64/linuxabi/sys2.rs (MIDDEN), arch/x86_64/linuxabi/sys3.rs (MIDDEN), arch/x86_64/linuxabi/vm.rs (MIDDEN), arch/x86_64/sched.rs (DESKTOP), audio/mod.rs (PRINCIPIA), boot.rs (DESKTOP), bootpace.rs (DESKTOP), bootwit.rs (VEIN), bus_route.rs (PRINCIPIA), console.rs (DESKTOP), deadman.rs (DESKTOP), drivers/block.rs (COMSCAN), drivers/dwi2c.rs (PRINCIPIA), drivers/ehci/btbond.rs (HOLOCRON), drivers/ehci/bthid.rs (HOLOCRON), drivers/ehci/mod.rs (DESKTOP), drivers/gpu/gen7_r11.rs (DESKTOP), drivers/hda.rs (DESKTOP), drivers/hda_amp.rs (PRINCIPIA), drivers/hidboot.rs (DESKTOP), drivers/i8042.rs (DESKTOP), drivers/realsense_imu.rs (SONDE), drivers/usb/uac.rs (DESKTOP), drivers/uvc.rs (SONDE), drivers/xhci/ftdi.rs (DESKTOP), drivers/xhci/isoch.rs (SONDE), drivers/xhci/mod.rs (DESKTOP), drivers/xhci/usbnet.rs (DESKTOP), flightring.rs (DESKTOP), fs/attrsys.rs (MIDDEN), fs/bootdisk.rs (INSTALLER), fs/bootfat.rs (HOLOCRON), fs/bootlog.rs (MIDDEN), fs/bootstep.rs (DESKTOP), fs/fat.rs (MIDDEN), fs/nameindex.rs (MIDDEN), fs/removable.rs (DESKTOP), fs/rootacl.rs (PRINCIPIA), fs/rootdisk.rs (MIDDEN), fs/sysleaf.rs (MIDDEN), fs/unafs.rs (MATRIX), fs/unafstime.rs (MIDDEN), fs/vfs.rs (MIDDEN), fs/volumes.rs (MIDDEN), hidstall.rs (DESKTOP), hw.rs (COMSCAN), install/ahciroot.rs (INSTALLER), lib.rs (PRINCIPIA), net_phy.rs (NET), net_tick.rs (ZIRCON), netring3.rs (MATRIX), pal.rs (DESKTOP), pointerfeel.rs (DESKTOP), power.rs (INSTALLER), procslot.rs (DESKTOP), prof.rs (DESKTOP), queuesleep.rs (DESKTOP), ring3abi.rs (MIDDEN), serialdoor.rs (MIDDEN), sessionwedge.rs (DESKTOP), smolnet.rs (ZIRCON), sync.rs (DESKTOP), termcolor.rs (DESKTOP), video/backlight.rs (PRINCIPIA), video/blitter.rs (DESKTOP), video/brightkeys.rs (DESKTOP), video/cursor.rs (DESKTOP), video/desktop_uefi.rs (DESKTOP), video/dimidle.rs (DESKTOP), video/edidsrc.rs (DESKTOP), video/fbcon.rs (DESKTOP), video/fbdirect.rs (DESKTOP), video/font.rs (DESKTOP), video/framebuffer.rs (DESKTOP), video/mod.rs (DESKTOP), video/panicscreen.rs (DESKTOP), video/renderwedge.rs (PRINCIPIA), video/screen.rs (DESKTOP), video/wcf.rs (DESKTOP), video/wcg.rs (DESKTOP), video/witness.rs (DESKTOP), wifi/firmware.rs (MIDDEN).

No kernel file names an application module or crate today (`mentions=` is 0 on all 157 rows). Kernel files name 254
items of mixed files (the kernel lock's `Mutex` from 48 of them); each is an `mitem` row in the registry.

A class changes by one edit of the registry row (with a ruling, other than R142, whose text names the file, when a
seeded APP-DEBT row becomes KERNEL); the per-file reasons are the rows' ` -- ` text, and the seat's classification is
`seedtool/classes.py` with `seedtool/kreasons.py`.
