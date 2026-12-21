# The seat's classification of every item of a MIXED file that a KERNEL file names at the seed (Round 6, item 2).
# kernel: any file may name it (reason). app: only its seeded namers (owner). Default per file; APP lists the app items.
FILE_WHY = {
    'drivers/block.rs': 'the block layer: block devices register and move blocks through it',
    'arch/aarch64/sched.rs': 'the aarch64 scheduler: tasks, secondary cores, yields',
    'arch/x86_64/sched.rs': 'the x86 scheduler: tasks, stacks, sleeps',
    'drivers/xhci/mod.rs': 'the xHCI host controller: its rings, bring-up and claim',
    'fs/vfs.rs': 'the VFS: backend trait, nodes, errors, EL0 path resolution',
    'fs/fat.rs': 'the FAT driver: mount, entries, errors',
    'video/blitter.rs': 'the 2D blit engine interface GPU drivers implement',
    'sync.rs': 'the kernel lock and its owner tracking',
    'arch/aarch64/syscall.rs': 'the aarch64 syscall boundary: handle rows, EL0 faults, input delivery to ring 3',
    'net_phy.rs': 'the NIC layer: raw NIC trait, smoltcp phy, lease gate',
    'fs/unafs.rs': 'the unafs filesystem: mount, locate, owner release',
    'smolnet.rs': 'the network stack poll and its witnesses',
    'arch/x86_64/clockcore.rs': 'the x86 clock: AP sync, masks, ms',
    'wifi/firmware.rs': 'Wi-Fi firmware staging',
    'video/fbcon.rs': 'the framebuffer console: print, clear, panel resume',
    'bootpace.rs': 'boot timing stamps',
    'tests.rs': 'the self-test registry and boot word kernel parts register through',
    'arch/x86_64/syscall.rs': 'the x86 syscall boundary: user base, handle rows, init',
    'hw.rs': 'the platform probe and gate',
    'drivers/xhci/ftdi.rs': 'the FTDI serial mirror',
    'video/backlight.rs': 'panel backlight hardware',
    'procslot.rs': 'process slot ids and slot vectors',
    'pal.rs': 'the input event queue',
    'arch/x86_64/linuxabi/vm.rs': 'the Linux-ABI address space (VMAs)',
    'video/mod.rs': 'the framebuffer and its writer',
    'arch/x86_64/interrupts.rs': 'the IDT and PIC',
    'drivers/xhci/usbnet.rs': 'the USB NIC raw rx/tx',
    'arch/aarch64/display_tegra.rs': 'Orin scan-out: beam position and EL0 fault note',
    'power.rs': 'shutdown and sleep',
    'prof.rs': 'the profiler tick and boot stack top',
    'arch/x86_64/linuxabi/sys3.rs': 'Linux-ABI file locks',
    'arch/x86_64/elf.rs': 'ELF segment mapping',
    'fs/bootdisk.rs': 'the boot disk: volume label and AHCI boot self-test',
    'fs/bootlog.rs': 'the boot log divert',
    'fs/removable.rs': 'removable media service',
    'console.rs': 'the kernel console',
    'hidstall.rs': 'the HID stall pump',
    'selftest.rs': 'serial capture for self-tests',
    'arch/x86_64/linuxabi/proc.rs': 'Linux-ABI process info',
    'arch/x86_64/linuxabi/sys.rs': 'Linux-ABI syscall retry',
    'drivers/ehci/mod.rs': 'the EHCI controller init',
    'drivers/dwi2c.rs': 'the DesignWare I2C probe',
    'boot.rs': 'the boot services gate',
    'video/edidsrc.rs': 'EDID read over the display AUX channel',
    'bootwit.rs': 'boot witness notes',
    'video/wcg.rs': 'cycle to microsecond conversion',
    # Round 8: found once #[path] modules took their declared names (gen7_r11.rs is `quad` under gen7_r10)
    'drivers/gpu/gen7_r11.rs': 'the GEN7 R11 GPU self-test entry, run by R10 under `tests gen7`',
}
APP = {
    'video/wm.rs::DESKTOP_BG': ('DESKTOP', 'the desktop background colour (window policy)'),
    'video/wm.rs::composite': ('DESKTOP', 'the window compositor pass (the window manager moves to ring 3)'),
    'video/wm.rs::damage_intersecting': ('DESKTOP', 'window damage tracking'),
    'video/wm.rs::focus_release': ('DESKTOP', 'window focus policy'),
    'arch/x86_64/syscall.rs::win_close_slot': ('DESKTOP', 'the window-service syscall closing a window slot'),
    'video/desktop_uefi.rs::activate': ('DESKTOP', 'the UEFI desktop bring-up'),
    'fs/users.rs::stage_resolved': ('HOLOCRON', 'the login session staging'),
    'video/dimidle.rs::drain_own': ('DESKTOP', 'idle dimming policy'),
    'video/dimidle.rs::last_activity_ms': ('DESKTOP', 'idle dimming policy clock'),
    'pointerfeel.rs::note_fine': ('DESKTOP', 'pointer feel (acceleration) policy'),
    'pwwire.rs::key_class': ('MIDDEN', "the shell's password table on the console wire"),
    'pwwire.rs::wire_note': ('MIDDEN', "the shell's password table on the console wire"),
    # Round 7 (review of 158d7f122): two items reclassified app
    'console.rs::Console': ('DESKTOP', 'the console struct holds the shell session, history, line editor and window chrome'),
    'arch/aarch64/syscall.rs::user_input_enqueue': ('DESKTOP', 'key routing to the strip, quarry and focus policy'),
}
# per-item kernel reasons where Round 7 touched a file
ITEM_WHY = {
    'arch/aarch64/syscall.rs::clear_detached': 'resets the address space\'s detached flag at slot teardown (slot lifecycle)',
    'arch/aarch64/syscall.rs::clear_handle_row': 'clears the slot\'s handle row at teardown before the slot is released',
    'arch/aarch64/syscall.rs::clear_hidden': 'resets the slot\'s hidden flag at teardown, at the one funnel every launcher passes',
    'arch/aarch64/syscall.rs::note_el0_irq': 'counts an IRQ taken while EL0 ran (preemption accounting)',
    'arch/aarch64/syscall.rs::record_el0_kill': 'records an EL0 task killed by a fault (the fault handler\'s bookkeeping)',
    'arch/aarch64/syscall.rs::slot_tables_warm': 'allocates the slot\'s ASID-keyed rows at claim so the dispatch paths never allocate',
    'arch/aarch64/syscall.rs::user_input_active': 'reads which ASID receives input (the delivery target, not the routing policy)',
}


def classify(key):
    if key in APP:
        o, why = APP[key]
        return ('app', o, why)
    if key in ITEM_WHY:
        return ('kernel', ITEM_WHY[key])
    mf = key.split('::')[0]
    return ('kernel', FILE_WHY[mf])   # KeyError: an unclassified mixed file is a seedgen failure
