# scratch: the seat's classification of the kernel's dependencies and files (the DESIGN's table; seedgen reads it).
# Owners (ring-3 programs that should own APP-DEBT). Each key is also the queue sub-row id KWOUT-<key>.
OWNERS = {
    'STRIA': 'Stria (crates/user-stria, handlers/stria)',
    'FACET': 'Facet (vessels/facet-view, handlers/facet)',
    'MATRIX': 'Matrix (handlers/matrix: Quarry, the file manager, as a ring-3 program)',
    'PRINCIPIA': 'Principia (crates/user-prefs, handlers/principia)',
    'HOLOCRON': 'Holocron (crates/user-holocron, handlers/holocron)',
    'MIDDEN': 'Midden (crates/user-midden, handlers/midden)',
    'TABULA': 'Tabula (handlers/tabula, crates/user-una)',
    'MICA': 'Mica (handlers/mica)',
    'GEODE': 'Geode (handlers/geode)',
    'VEIN': 'Vein (crates/user-diag, handlers/vein)',
    'VUG': 'Vug (crates/user-vug, vessels/vug-view)',
    'SONDE': 'Sonde (handlers/sonde)',
    'PULSE': 'Pulse (crates/user-pulse, vessels/pulse)',
    'AETHER': 'Aether (crates/user-aether)',
    'LUMEN': 'Lumen (crates/user-lumen)',
    'COMSCAN': 'Comscan (handlers/comscan)',
    'ZIRCON': 'Zircon (handlers/zircon: time)',
    'AULE': 'Aule (handlers/aule: the builder)',
    'INSTALLER': 'the installer (vessels/una-installer, Amber Bytes)',
    'DESKTOP': 'owed program: a ring-3 desktop shell and window server (none exists yet)',
    'TESTS': 'owed program: a ring-3 test runner (none exists yet)',
    'NET': 'owed program: a ring-3 name resolver (none exists yet)',
    'SOUND': 'owed program: a ring-3 sound server (none exists yet)',
    'CAMERA': 'owed program: a ring-3 camera viewer (none exists yet)',
}

# Direct dependencies: name -> (class, owner-or-None, reason). Cites come from cites.json (first code use).
DEPS = {
    'lazy_static': ('KERNEL', None, 'lazily built kernel statics (the serial port, the IDT)'),
    'spin': ('KERNEL', None, 'the spin lock under crate::sync::Mutex and spin::Once'),
    'volatile': ('KERNEL', None, 'MMIO volatile wrapper; no use in kernel/src today (removal owed)'),
    'linked_list_allocator': ('KERNEL', None, 'the kernel heap allocator'),
    'font8x8': ('KERNEL', None, 'the 8x8 glyphs of the boot and panic console'),
    'cfg-if': ('KERNEL', None, 'the per-arch module switch'),
    'unaos-boot-info': ('KERNEL', None, 'the loader-to-kernel boot record'),
    'una-abi': ('KERNEL', None, 'the ring-3 ABI (syscall numbers and wire layouts)'),
    'midden_core': ('APP-DEBT', 'MIDDEN', 'the shell interpreter (verb table, parser) running in ring 0'),
    'jobs_core': ('APP-DEBT', 'MICA', 'the jobs records core (Mica) behind a shell verb and Quarry'),
    'exfat_core': ('KERNEL', None, 'the exFAT reader the kernel mounts removable volumes with'),
    'prefs_core': ('APP-DEBT', 'PRINCIPIA', 'the preference store schema; preferences are a service'),
    'palette_core': ('APP-DEBT', 'DESKTOP', 'the desktop colour table (the look), not kernel business'),
    'trash_core': ('APP-DEBT', 'MATRIX', 'the Trash rules; a file manager policy'),
    'vein_core': ('APP-DEBT', 'VEIN', 'Vein prefs rules read by the Lumen witness'),
    'holocron_core': ('APP-DEBT', 'HOLOCRON', 'the keyring core (seal, wipe); a key service'),
    'wifi_core': ('KERNEL', None, 'the 802.11 frame and firmware codec the Wi-Fi driver speaks'),
    'usbnet_core': ('KERNEL', None, 'the USB Ethernet framing codec the usbnet driver speaks'),
    'probe_core': ('APP-DEBT', 'SONDE', 'the Sonde probe program\'s record format and statistics (an app core); two drivers name it at counted places'),
    'diag_core': ('APP-DEBT', 'VEIN', 'the record formats of the installer\'s diagnosis program (crates/user-diag); the boot witness names it at counted places'),
    'audio_core': ('APP-DEBT', 'STRIA', 'the audio decoders and resampler (Stria)'),
    'demux_core': ('APP-DEBT', 'STRIA', 'the video container demuxer (Stria)'),
    'amber_core': ('KERNEL', None, 'the GPT reader the kernel finds its root with'),
    'elf_core': ('KERNEL', None, 'the ELF reader the ring-3 loader maps programs with'),
    'type_core': ('APP-DEBT', 'MATRIX', 'the MIME type table; typing files is a service'),
    'type_registry_core': ('APP-DEBT', 'MATRIX', 'the type registry (which program opens what)'),
    'ldso_core': ('APP-DEBT', 'AULE', 'dynamic linking (resolve, relocate, TLS) is the ring-3 loader\'s job; mapping the interpreter is the kernel\'s'),
    'crypto_core': ('KERNEL', None, 'hashes and ciphers the kernel itself needs (boot digest, WPA, entropy)'),
    'pixel_core': ('APP-DEBT', 'FACET', 'the still-image decoders (PNG, JPEG, raw) and svg_core'),
    'icc_core': ('APP-DEBT', 'FACET', 'ICC colour transforms'),
    'font_core': ('APP-DEBT', 'DESKTOP', 'the outline font rasteriser and shaping beyond the boot console'),
    'net': ('KERNEL', None, 'the wire-format parsers of the network stack'),
    'fdt': ('KERNEL', None, 'the flattened device tree reader'),
    'rast': ('APP-DEBT', 'VUG', 'a software 3D rasteriser behind a demo'),
    'noto-sans-mono-bitmap': ('KERNEL', None, 'the bitmap glyphs of the framebuffer console'),
    'vp8_core': ('APP-DEBT', 'STRIA', 'a video decoder (media player in ring 0)'),
    'av1_core': ('APP-DEBT', 'STRIA', 'a video decoder (media player in ring 0)'),
    'yuv_core': ('APP-DEBT', 'STRIA', 'the media player colour conversion'),
    'timeline_core': ('APP-DEBT', 'STRIA', 'the editor timeline model (an editor in ring 0)'),
    'h264enc_core': ('APP-DEBT', 'STRIA', 'the editor export encoder'),
    'h264_core': ('APP-DEBT', 'STRIA', 'a video decoder used by the editor test'),
    'unafs': ('KERNEL', None, 'the native filesystem the kernel mounts as root'),
    'geode_core': ('APP-DEBT', 'GEODE', 'the .geode archive codec'),
    'smoltcp': ('KERNEL', None, 'the TCP/IP stack ring 3 sockets ride on'),
    'unaos-xusb-fw': ('KERNEL', None, 'the Tegra xHCI controller firmware blob (optional)'),
    'x86_64': ('KERNEL', None, 'x86 page tables, descriptors, port I/O'),
    'uart_16550': ('KERNEL', None, 'the x86 serial port driver'),
}

# File classes. APP-DEBT: path -> (owner, reason). Anything not here is KERNEL with the reason of its rule.
APP = {}
def app(owner, reason, *paths):
    for p in paths:
        APP[p] = (owner, reason)

app('STRIA', 'the media player job and the timeline editor (an application in ring 0)', 'video/vplay.rs')
app('STRIA', 'the A/V player window (an application face)', 'video/player.rs')
app('STRIA', "the editor's export (encode and mux)", 'video/export.rs')
app('STRIA', "Stria's ring-3 witness fixture", 'striaapp.rs')
app('STRIA', 'a WAV player on the HDA stream', 'drivers/hda_play.rs')
app('SOUND', 'mixes and resamples every program\'s sound into the one sink: a sound server (the sink seam stays kernel; split owed)', 'audio/mixer.rs')
app('STRIA', 'the sound opener routing (which program plays a file)', 'soundopeners.rs')
app('FACET', 'the image viewer', 'video/facet.rs', 'video/facet_anim.rs', 'video/facet_raw.rs')
app('DESKTOP', 'the screenshot PNG encoder stub', 'video/png.rs')
app('MATRIX', 'Quarry, the file manager (R50 keeps it always running; it is an application)',
    'video/quarry.rs', 'video/quarry/attrcols.rs', 'video/quarry/columns.rs', 'video/quarry/dragdrop.rs',
    'video/quarry/folderview.rs', 'video/quarry/getinfo.rs', 'video/quarry/iconview.rs', 'video/quarry/live.rs',
    'video/quarry/livedir.rs', 'video/quarry/millercols.rs', 'video/quarry/openers.rs', 'video/quarry/openwith.rs',
    'video/quarry/ops.rs', 'video/quarry/quicklook.rs', 'video/quarry/sidebar.rs', 'video/quarry/toolbar.rs',
    'video/quarry/undo.rs')
app('MATRIX', 'the Trash', 'fs/trash.rs')
app('COMSCAN', 'a camera card shown as a volume over PTP: a device profile that is a service', 'fs/ptpfs.rs')
app('MATRIX', 'the file-type registry and associations (which program opens what)', 'fs/assoc.rs')
app('MATRIX', "the program-resources registrar (icons and names for the dock and Quarry)", 'fs/appres.rs')
app('MATRIX', 'media facts sniffed into attributes (an indexer)', 'fs/attrfacts.rs')
app('MATRIX', 'file typing by sniffing content with the media cores: a file-type table and media decoding', 'fs/filetype.rs')
app('MATRIX', 'find-files-by-name serving the launcher and Quarry (an app service over the VFS, not the VFS lookup)', 'fs/search.rs')
app('MATRIX', 'which program may be offered to open a type: the trust rule of the app-association table, not an access check on a process', 'fs/apptrust.rs')
app('CAMERA', 'the camera picture decoded and shown in a window: a viewer and media decoding (the isochronous stream assembly stays kernel; split owed)', 'drivers/xhci/uvc.rs')
app('DESKTOP', 'the trackpad gesture stage, driven by preferences: how the desktop behaves (the report path stays the driver\'s; split owed)', 'drivers/ehci/tpgest.rs')
app('INSTALLER', 'the OS writing its own boot files: a self-updater', 'arch/aarch64/selfup_tegra.rs')
app('TABULA', 'the text viewer, text editor and rich text', 'video/fileview.rs', 'video/textedit.rs', 'video/richtext.rs')
app('TABULA', "UnaIDE's ring-3 witness fixture", 'unaapp.rs')
app('PRINCIPIA', 'the Settings window and its panes', 'video/settings.rs', 'video/settingsfiles.rs',
    'video/appearance.rs', 'video/loginitems.rs', 'video/notifypane.rs', 'video/look.rs')
app('PRINCIPIA', 'the preference store and its client', 'prefs.rs', 'prefs_client.rs', 'prefchanged_fx.rs')
app('PRINCIPIA', 'the locale and the time-zone table (owed B701 per its CHARTER)', 'clock/locale.rs', 'clock/tz.rs')
app('INSTALLER', 'the A/B update images and slot choice: an updater', 'install/abimage.rs', 'install/abslot.rs')
app('HOLOCRON', 'the keyring and its classed-record store', 'keyring.rs', 'fs/holocron.rs')
app('HOLOCRON', 'sealing Bluetooth link keys into the keyring: a key store client', 'drivers/ehci/btkeyseal.rs')
app('HOLOCRON', 'the user record store, its format and the login session: an account store (who a process is stays kernel; split owed)', 'fs/users.rs')
app('MIDDEN', 'the shell, its task, its line editor and its help', 'shell.rs', 'shelltask.rs', 'shellux.rs',
    'help.rs', 'help/index.rs', 'video/helpwin.rs')
app('MIDDEN', "Midden's ring-3 witness fixture", 'middenapp.rs')
app('MIDDEN', 'the program-name note reader of the interpreter', 'execname.rs')
app('MIDDEN', 'the shell\'s password table applied to the console wire (the wire stays kernel; split owed)', 'pwwire.rs')
app('MIDDEN', 'the shell fetch verb (HTTP)', 'net_fetch.rs')
app('MIDDEN', 'the terminal selection', 'video/termsel.rs')
app('MIDDEN', 'the shell wifi verb', 'wifi/verb.rs')
app('NET', 'the DNS resolver: a client of the stack, not the stack the kernel serves sockets from', 'net_dns.rs')
app('ZIRCON', 'the SNTP time client: a service; the kernel clock only takes the time', 'net_sntp.rs', 'net_sntp_client.rs')
app('MICA', 'the jobs records store', 'fs/jobs.rs')
app('GEODE', 'the .geode archive writer', 'fs/geodew.rs')
app('VEIN', 'self-diagnosis (crates/user-diag is its ring-3 program)', 'selfdiag.rs')
app('VUG', 'a spinning-cube 3D demo', 'rast_demo.rs')
app('SONDE', "a test fixture exercising the Sonde probe program (`tests sonde`)", 'sonde.rs')
app('PULSE', 'the core-load window, the activity window and the perf HUD', 'video/pulsewin.rs',
    'video/activity.rs', 'video/perfhud.rs')
app('AETHER', "Aether's ring-3 witness fixture", 'aether.rs')
app('LUMEN', "Lumen's ring-3 witness fixture", 'lumen.rs')
app('COMSCAN', 'MTP and PTP: device profiles that are services', 'drivers/xhci/mtp.rs', 'drivers/xhci/ptp.rs')
app('COMSCAN', 'Bluetooth A2DP, AVRCP and SDP: device profiles that are services',
    'drivers/bt/avctp.rs', 'drivers/bt/avdtp.rs', 'drivers/bt/sdp.rs')
app('AULE', 'test fixtures exercising apps (compilers run by `tests`)',
    'arch/x86_64/linuxabi/selfbuild.rs', 'arch/x86_64/linuxabi/selfbuild2.rs', 'arch/x86_64/linuxabi/selfbuild3.rs',
    'arch/x86_64/linuxabi/selfbuild4.rs', 'arch/x86_64/linuxabi/selfbuild5.rs', 'arch/x86_64/linuxabi/selfbuild6.rs')
app('AULE', 'dynamic linking run in ring 0 (the ring-3 loader\'s job)', 'arch/x86_64/linuxabi/ldso.rs')
app('AULE', 'the source-tree reader and extractor (tar, inflate)', 'selfhost/mod.rs', 'selfhost/extract.rs',
    'selfhost/inflate.rs', 'selfhost/tar.rs')
app('INSTALLER', 'the installer engine and its windows', 'install/mod.rs', 'install/partition.rs', 'install/clone.rs',
    'install/fat32.rs', 'install/gpt.rs', 'install/pi.rs', 'install/selfinstall.rs', 'install/selfguard.rs',
    'install/unafsmirror.rs', 'install/uninstall.rs', 'video/install3.rs', 'video/instgui.rs')
app('TESTS', 'the test suite as a kernel command, holding app fixtures (self-tests of kernel parts stay kernel; split owed)', 'tests.rs', 'tests_watch.rs',
    'selftest.rs', 'smallfix3.rs', 'smallfix4.rs', 'smallfix5.rs', 'smallfix6.rs', 'smallfix7.rs')
DESKTOP_FILES = [
    'video/a11y.rs', 'video/a11yfilter.rs', 'video/appmenu.rs', 'video/appswitch.rs', 'video/bezel.rs',
    'video/capture.rs', 'video/ceramic.rs', 'video/clipboard.rs', 'video/colour.rs', 'video/crystal.rs',
    'video/desktop.rs', 'video/desktop_firmware.rs', 'video/desktopbuild.rs', 'video/dialog.rs', 'video/dnd.rs',
    'video/dock.rs', 'video/dpi.rs', 'video/draw.rs', 'video/keymap.rs', 'video/knurl.rs', 'video/lag.rs',
    'video/launcher.rs', 'video/lock.rs', 'video/login.rs', 'video/loginrender.rs', 'video/loginwindow.rs',
    'video/menubar.rs', 'video/metrics.rs', 'video/motion.rs', 'video/notify.rs', 'video/paper.rs',
    'video/powerui.rs', 'video/prtscr.rs', 'video/rowstore.rs', 'video/shortcuts.rs', 'video/shotmask.rs',
    'video/shotsel.rs', 'video/softy/chrome.rs', 'video/softy/mod.rs', 'video/softy/paint.rs',
    'video/softy/palette.rs', 'video/softy/startmenu.rs', 'video/softy/taskbar.rs', 'video/status.rs',
    'video/statusmenu.rs', 'video/strip.rs', 'video/svclatch.rs', 'video/sysmenu.rs', 'video/text.rs',
    'video/theme.rs', 'video/toast.rs', 'video/veilcost.rs', 'video/wallpaper.rs', 'video/wincap.rs',
    'video/winlist.rs', 'video/winmemory.rs', 'video/winmenu.rs', 'video/winsnap.rs', 'video/zoom.rs',
    'video/filesearch.rs', 'video/wm.rs', 'ui.rs', 'ui_status.rs', 'splash.rs', 'window2.rs', 'loginfurn.rs',
    'input/gestures.rs',
]
DESKTOP_WHY = {
    'video/wm.rs': 'the window table and window policy with the compositor (scan-out, surface memory and input delivery stay kernel; split owed)',
    'video/text.rs': 'UI text layout over the outline fonts, beyond the boot console',
    'video/draw.rs': 'the GUI drawing kit: how the desktop looks',
    'video/colour.rs': 'a software ICC colour transform in the scan-out copy: colour management (a panel gamma table would be scan-out; split owed)',
    'video/keymap.rs': "the desktop's key bindings",
    'input/gestures.rs': 'the trackpad gesture recogniser: how the desktop behaves',
    'splash.rs': 'a picture drawn at boot; booting does not need it (the boot console is kernel)',
    'video/login.rs': 'the login screen', 'loginfurn.rs': 'the bare login', 'video/loginwindow.rs': 'the login users list',
    'video/prtscr.rs': 'the screenshot tool', 'video/shotmask.rs': 'the screenshot tool', 'video/shotsel.rs': 'the screenshot tool',
}
for p in DESKTOP_FILES:
    app('DESKTOP', DESKTOP_WHY.get(p, 'desktop furniture or window-server policy (an application face)'), p)

# KERNEL reasons by rule (first prefix match wins); explicit files first.
KERNEL_FILE = {
    'main.rs': 'the kernel entry', 'lib.rs': 'the crate root', 'allocator.rs': 'the heap',
    'pipe.rs': 'IPC: a launched program\'s console pipe', 'bus.rs': 'IPC: the message bus codec',
    'bus_route.rs': 'IPC: verb routing to ring-3 fulfillers', 'netring3.rs': 'ring-3 sockets',
    'smolnet.rs': 'the TCP/IP adapter', 'net_phy.rs': 'the NIC to stack adapter', 'net_tick.rs': 'the network drive seam',
    'console.rs': 'the boot console', 'termcolor.rs': 'the boot console cell attributes',
    'termring.rs': 'the console output channel', 'pal.rs': 'the platform event layer', 'user.rs': 'the session identity',
    'video/mod.rs': 'the video module root', 'video/framebuffer.rs': 'the framebuffer surface',
    'video/screen.rs': 'the double-buffered scan-out surface', 'video/blitter.rs': "the compositor's blitter (device side)",
    'video/beam.rs': 'present against the raster (device side)', 'video/cursor.rs': 'the pointer sprite in the scan-out (device side)',
    'video/cursorshape.rs': 'the sprite shape seam (device side)', 'video/fbcon.rs': 'the framebuffer console',
    'video/font.rs': 'the console glyph face', 'video/panicscreen.rs': 'the panic screen',
    'video/witness.rs': 'the render-path witness', 'video/edidsrc.rs': 'the EDID source (driver)',
    'video/backlight.rs': 'the panel backlight driver', 'video/lidsleep.rs': 'the lid sleep driver',
    'video/brightkeys.rs': 'brightness keys to the backlight driver', 'video/dimidle.rs': 'display idle blanking (power)',
    'video/desktop_uefi.rs': 'compositor bring-up on the x86 panel (device side)', 'video/wcf.rs': 'the scan-out read instrument',
    'video/wcg.rs': 'the window-path garble instrument', 'video/wcpar.rs': "the compositor's band workers (device side)",
    'video/vperf.rs': 'the video-path instrument', 'video/fbdirect.rs': 'the direct-framebuffer paint registry',
    'video/renderwedge.rs': "the render task's bounded waits", 'drivers/smart.rs': 'the AHCI driver SMART half',
}
KERNEL_RULES = [
    ('arch/x86_64/linuxabi/', 'the Linux syscall personality (the syscall boundary)'),
    ('arch/', 'arch: boot, memory, scheduling, interrupts, syscalls, board drivers'),
    ('drivers/', 'a device driver'),
    ('wifi/', 'the Wi-Fi driver and its 802.11 link'),
    ('fs/', 'a filesystem, the VFS or the kernel stores under it'),
    ('install/', 'a disk write permit'),
    ('input/', 'the input driver path'),
    ('audio/', 'the audio sink seam (device side)'),
    ('bus/', 'the bus attribute surface'),
    ('clock/', 'the wall clock'),
    ('', 'kernel instrument, boot, scheduling or console'),
]
