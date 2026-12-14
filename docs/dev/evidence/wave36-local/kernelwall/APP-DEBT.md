# What is in the kernel that is not kernel business (2026-12-14)

The record of GATE-KERNELWALL's seed (SR10264, R142). Measured at base 99a98dab6: the kernel has 443 source files
(626,543 lines) and 47 direct dependencies. 188 of those files (209,480 lines) and 25 of those dependencies are
application code: they belong in programs that run outside the kernel.

The class of every row is the seat's engineering call, by this rule. **Kernel:** memory, scheduling, IPC and the
bus, the syscall boundary, device drivers and their protocol state machines, filesystems and the block layer, the
network stack the kernel serves sockets from, enforcing who a process is and what it may open, the compositor's device
side (scan-out, surface memory, input delivery to the focused window), boot and panic paths with the boot console's
font, and self-tests of those things. **Not kernel:** anything that decides how the desktop looks or behaves, any app
or app-like face, media decoding and encoding, colour management beyond scan-out, preference and account stores and
their formats, file-type and app-association tables, device profiles that are services, and test fixtures that
exercise apps. A file that mixes both is not kernel, and the split is owed.

One row per owner: the program that should hold this code. "Owed program" means no such program exists yet.
Lines are each group's ceiling in the gate's registry (`unaos/scripts/kernelwall.registry`); a ceiling only goes down.

| Owner | Files | Lines | Three biggest files | What it is | Ring-3 owner |
|---|---:|---:|---|---|---|
| DESKTOP | 69 | 97,194 | video/wm.rs 34,128 · video/dock.rs 5,393 · video/desktop.rs 4,217 | Windows, dock, menu bar, login screen, the look and the fonts beyond the boot console | owed program: a desktop shell and window server |
| MATRIX | 24 | 20,783 | video/quarry/live.rs 5,588 · video/quarry/ops.rs 1,732 · video/quarry/livedir.rs 1,483 | The file manager, the trash, file types and which program opens what | Matrix (Quarry) |
| MIDDEN | 12 | 13,629 | shell.rs 9,073 · video/termsel.rs 1,333 · wifi/verb.rs 633 | The command shell and its commands | Midden |
| PRINCIPIA | 11 | 13,113 | video/settings.rs 6,581 · prefs.rs 2,582 · prefs_client.rs 2,342 | The Settings window and the preference store | Principia |
| STRIA | 6 | 10,903 | video/vplay.rs 5,392 · video/player.rs 2,450 · drivers/hda_play.rs 1,907 | The media player and the video editor, with eight media crates | Stria (hard: may only shrink) |
| TESTS | 8 | 10,826 | tests.rs 8,768 · selftest.rs 1,219 · tests_watch.rs 360 | The test suite run as a kernel command, mostly app fixtures | owed program: a test runner |
| INSTALLER | 15 | 10,118 | install/partition.rs 1,702 · video/instgui.rs 1,313 · install/selfinstall.rs 1,226 | The installer and the self-updater | the installer |
| HOLOCRON | 4 | 7,085 | fs/users.rs 4,140 · fs/holocron.rs 1,836 · keyring.rs 932 | The keyring and the user account records | Holocron |
| COMSCAN | 6 | 6,393 | drivers/xhci/ptp.rs 2,155 · drivers/xhci/mtp.rs 1,316 · drivers/bt/avdtp.rs 1,207 | Camera and phone file transfer, Bluetooth audio profiles, and an SBC audio encoder (783 lines more, compiled in from libs/media/sbc_core) | Comscan |
| FACET | 3 | 3,248 | video/facet.rs 2,342 · video/facet_anim.rs 522 · video/facet_raw.rs 384 | The image viewer and the image decoders | Facet |
| AULE | 11 | 3,158 | selfhost/extract.rs 1,083 · selfhost/mod.rs 436 · arch/x86_64/linuxabi/ldso.rs 269 | Self-build fixtures and dynamic linking done in the kernel | Aule |
| TABULA | 4 | 2,358 | video/textedit.rs 767 · unaapp.rs 679 · video/fileview.rs 615 | The text viewer and editor | Tabula |
| PULSE | 3 | 2,295 | video/pulsewin.rs 1,001 · video/perfhud.rs 759 · video/activity.rs 535 | The activity and load windows | Pulse |
| VUG | 1 | 1,244 | rast_demo.rs 1,244 | A spinning-cube 3D demo | Vug |
| SOUND | 1 | 1,205 | audio/mixer.rs 1,205 | Mixing every program's sound into the speaker | owed program: a sound server |
| CAMERA | 1 | 1,172 | drivers/xhci/uvc.rs 1,172 | The camera picture decoded and shown in a window | owed program: a camera viewer |
| MICA | 1 | 972 | fs/jobs.rs 972 | The jobs records | Mica |
| SONDE | 1 | 847 | sonde.rs 847 | A test fixture for the Sonde probe | Sonde |
| LUMEN | 1 | 634 | lumen.rs 634 | A test fixture for Lumen | Lumen |
| GEODE | 1 | 611 | fs/geodew.rs 611 | The .geode archive writer | Geode |
| ZIRCON | 2 | 598 | net_sntp_client.rs 472 · net_sntp.rs 126 | Setting the clock from the network | Zircon |
| AETHER | 1 | 461 | aether.rs 461 | A test fixture for Aether | Aether |
| VEIN | 1 | 372 | selfdiag.rs 372 | The installer's self-diagnosis | Vein |
| NET | 1 | 261 | net_dns.rs 261 | Looking up names (DNS) | owed program: a name resolver |

The 25 dependencies by owner: STRIA audio_core av1_core demux_core h264_core h264enc_core timeline_core vp8_core
yuv_core · DESKTOP font_core palette_core · MATRIX trash_core type_core type_registry_core · FACET pixel_core icc_core
(and through pixel_core, raw_core and svg_core) · VEIN vein_core diag_core · PRINCIPIA prefs_core · MIDDEN midden_core ·
HOLOCRON holocron_core · MICA jobs_core · SONDE probe_core · AULE ldso_core · VUG rast · GEODE geode_core.

Files that mix both and owe a split (the kernel half stays): video/wm.rs (scan-out, surface memory and input delivery
stay), fs/users.rs (who a process is stays), tests.rs and the other TESTS files (self-tests of kernel parts stay),
drivers/xhci/uvc.rs (the camera stream stays), audio/mixer.rs (the speaker seam stays), drivers/ehci/tpgest.rs (the
trackpad report stays), video/colour.rs (a panel gamma table would stay), pwwire.rs (the console wire stays).

Eleven places where a kernel file still uses an application crate are counted and may only go down:
arch/aarch64/syscall.rs (holocron_core 1, midden_core 1), arch/x86_64/elf.rs (midden_core 5), arch/x86_64/syscall.rs
(holocron_core 1), bootwit.rs (diag_core 6), drivers/dwi2c.rs (prefs_core 4), drivers/realsense_imu.rs (probe_core 2),
drivers/uvc.rs (probe_core 1), fs/rootacl.rs (prefs_core 2), fs/unafs.rs (type_core 3), video/backlight.rs (prefs_core 4).

A class changes by one edit of the registry row (with a ruling other than R142 when a seeded APP-DEBT row becomes
KERNEL); the per-file reasons are the rows' ` -- ` text, and the seat's classifier is `seedtool/classes.py`.
