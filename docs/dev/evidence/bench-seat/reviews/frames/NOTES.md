# F1 frames review notes (exec-platform 3b06dbf7f..762122a74), read-only
- Pi cuts: low96 covers image/.bss/V3D arena/sec stacks/L1,L2_USER,L3_USER/mailbox buf/heap [32,80MiB). Slot tables = heap. FB staged in build_boot_info before stage. Identity: L2_USER 0-1G Normal, L1[1],[2] Normal, L1[3] Device -> above3g cut correct.
- virt: only CONVENTIONAL -> Usable (bootloader main.rs:1072); BootServicesData -> Reserved. gib mask == boot_virt::ram_gib_mask.
- x86: discovery lifted unchanged except IMAGE_LIMIT -> USER_WINDOW_BYTES (same const, elf.rs:24). Page tables from heap.
- Lock leaf; selftest allocs Vec under lock (frames.rs:699-705).
- vm.rs:216-218 decrements POOL_PAGES_USED even when free_page refuses.
- reserved parse incompleteness (capped / cells) is report-only -> uncut reserved ranges (unsafe direction). Pi: resv only when src==Dtb.
- Orin: tests-at-boot reachable via UNAOS_TESTS_AT_BOOT=1 (arroyo:739) on any verb -> selftest at boot on Orin.
- VERDICTS: n!=0 FAIL already at base on tests-at-boot lanes (tests.rs:515); no spec pins it; TESTS: deferred= not pinned to a number.
Verdict: PASS WITH CONDITIONS.
