# READSIDE (SR10244) hunk table

Every hunk of every source commit, classified. Class: read (read side), save (save side), shared (both in one hunk), docs. Taken: taken / taken, changed / left. Layer: the re-cut commit that carries it (L0 a89d58ff0 .. L5 0ee515dcc). Hunk = the new-side line and git's function context.

| commit | branch | file | hunk | class | taken | layer | what changed and why |
|---|---|---|---|---|---|---|---|
| 7bd8844e7 | exec-aetherfont | unaos/crates/kernel/src/arch/x86_64/syscall.rs | +30057 fn sys_pathio(nr: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> i64 { | read | taken | L0 a89d58ff0 |  |
| 7bd8844e7 | exec-aetherfont | unaos/crates/kernel/src/arch/x86_64/syscall.rs | +32610 pub fn end_bus_row(row: usize, rgen: u64) -> Option<(u64, usize, &'sta | read | taken | L0 a89d58ff0 |  |
| 7bd8844e7 | exec-aetherfont | unaos/crates/kernel/src/fs/attrsys.rs | +27 pub fn errno_of(e: &VfsError) -> i64 { | read | taken | L0 a89d58ff0 |  |
| 7bd8844e7 | exec-aetherfont | unaos/crates/kernel/src/fs/attrsys.rs | +45 pub fn errno_name(e: i64) -> &'static str { | read | taken | L0 a89d58ff0 |  |
| 7bd8844e7 | exec-aetherfont | unaos/crates/kernel/src/fs/fat.rs | +906 fn read_sectors(source: BlockSource, lba: u64, buf: &mut [u8]) -> Resu | read | taken | L0 a89d58ff0 |  |
| 7bd8844e7 | exec-aetherfont | unaos/crates/kernel/src/fs/fat.rs | +4694 pub fn fat_reason(e: FatError) -> &'static str { | read | taken | L0 a89d58ff0 |  |
| 7bd8844e7 | exec-aetherfont | unaos/crates/user-aether/src/main.rs | +24  | read | taken | L0 a89d58ff0 |  |
| 7bd8844e7 | exec-aetherfont | unaos/crates/user-aether/src/main.rs | +814 pub extern "C" fn _start() -> ! { | read | taken | L0 a89d58ff0 |  |
| 7bd8844e7 | exec-aetherfont | unaos/crates/user-aether/src/sys.rs | +101 fn path_read(path: &[u8], offset: u64, out: &mut [u8]) -> i64 { | read | taken | L0 a89d58ff0 |  |
| 7bd8844e7 | exec-aetherfont | unaos/crates/user-aether/src/sys.rs | +121 pub fn read_file(path: &[u8], max: usize) -> Result<(alloc::vec::Vec<u | read | taken | L0 a89d58ff0 |  |
| 7bd8844e7 | exec-aetherfont | unaos/crates/user-aether/src/sys.rs | +152 fn read_open(path: &[u8], max: usize) -> Result<(alloc::vec::Vec<u8>,  | read | taken | L0 a89d58ff0 |  |
| 7bd8844e7 | exec-aetherfont | unaos/crates/user-aether/src/txt.rs | +45 pub struct Txt { | read | taken | L0 a89d58ff0 |  |
| 7bd8844e7 | exec-aetherfont | unaos/crates/user-aether/src/txt.rs | +65 impl Why { | read | taken | L0 a89d58ff0 |  |
| 7bd8844e7 | exec-aetherfont | unaos/crates/user-aether/src/txt.rs | +83 pub fn load() -> (Txt, Option<Why>) { | read | taken | L0 a89d58ff0 |  |
| 7bd8844e7 | exec-aetherfont | unaos/crates/user-aether/src/txt.rs | +102 pub fn load() -> (Txt, Option<Why>) { | read | taken | L0 a89d58ff0 |  |
| 7bd8844e7 | exec-aetherfont | unaos/crates/user-aether/src/txt.rs | +131 pub fn load() -> (Txt, Option<Why>) { | read | taken | L0 a89d58ff0 |  |
| 7bd8844e7 | exec-aetherfont | unaos/crates/user-aether/src/txt.rs | +235 impl Txt { | read | taken | L0 a89d58ff0 |  |
| 7bd8844e7 | exec-aetherfont | unaos/scripts/specs/x86-aether.spec | +70 REQUIRE :: AETHER: justify -> PASS lines=2 right=\d+\.\d\d box=\d+\.\d | read | taken | L0 a89d58ff0 |  |
| 7771df733 | exec-aetherfont | docs/dev/LEDGER.md | +1434 Status enum (a cell BEGINS with one of): 'open' · 'fixed-unflown' · 'f | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 7771df733 | exec-aetherfont | docs/dev/evidence/wave36-local/aetherfont/check.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 7771df733 | exec-aetherfont | docs/dev/evidence/wave36-local/aetherfont/design.md | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 7771df733 | exec-aetherfont | docs/dev/evidence/wave36-local/aetherfont/expected-fnv.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 7771df733 | exec-aetherfont | docs/dev/evidence/wave36-local/aetherfont/gates.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 7771df733 | exec-aetherfont | docs/dev/evidence/wave36-local/aetherfont/index.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 7771df733 | exec-aetherfont | docs/dev/evidence/wave36-local/aetherfont/run-f1.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 7771df733 | exec-aetherfont | docs/dev/evidence/wave36-local/aetherfont/run-f2.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 7771df733 | exec-aetherfont | docs/dev/evidence/wave36-local/aetherfont/run-f3.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 7771df733 | exec-aetherfont | docs/dev/evidence/wave36-local/aetherfont/run-f4.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 7771df733 | exec-aetherfont | docs/dev/evidence/wave36-local/aetherfont/run-w1.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 7771df733 | exec-aetherfont | docs/dev/evidence/wave36-local/aetherfont/witness-kernel.diff | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 7771df733 | exec-aetherfont | docs/dev/evidence/wave36-local/aetherfont/witness-user.diff | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| ebaf87320 | exec-busykernel | Cargo.lock | +5795 dependencies = [ | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | Cargo.toml | +18 members = [ | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/Cargo.lock | +587 dependencies = [ | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/Cargo.lock | +630 dependencies = [ | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/arroyo | +9441 BRACEPY | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/Cargo.toml | +3964 prefs_core = { path = "../../libs/sys/prefs_core" } | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +7596 enum SpawnErr { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +7632 fn load_program_into_slot(name: &str) -> Result<Loaded, SpawnErr> { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +7656 fn load_program_into_slot(name: &str) -> Result<Loaded, SpawnErr> { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +26108 fn sys_pathio(nr: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> i64 { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/linuxabi/sys.rs | +165 fn list_dir(path: &str) -> Result<Vec<(String, bool)>, i64> { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/linuxabi/sys.rs | +397 pub fn write_desc(d: &Desc, v: &[u8], off: Option<u64>) -> i64 { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/linuxabi/sys.rs | +514 fn do_lseek(p: &mut LinuxProc, fd: u64, off: i64, whence: u64) -> i64  | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/linuxabi/sys3.rs | +259 fn ftruncate(p: &mut LinuxProc, fdn: u64, len: i64) -> i64 { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/linuxabi/sys3.rs | +278 fn truncate_path(p: &mut LinuxProc, path_va: u64, len: i64) -> i64 { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/linuxabi/sys3.rs | +298 fn fallocate(p: &mut LinuxProc, fdn: u64, mode: u64, off: i64, len: i6 | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/linuxabi/sys3.rs | +579 pub fn handle(p: &mut LinuxProc, info: &Arc<ProcInfo>, nr: u64, a: [u6 | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/linuxabi/vm.rs | +418 impl AddrSpace { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/syscall.rs | +13576 fn sys_read(handle: u64, buf: u64, len: u64) -> i64 { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/syscall.rs | +13598 fn sys_read(handle: u64, buf: u64, len: u64) -> i64 { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/syscall.rs | +13613 fn sys_read(handle: u64, buf: u64, len: u64) -> i64 { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/syscall.rs | +13621 fn sys_read(handle: u64, buf: u64, len: u64) -> i64 { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/syscall.rs | +13649 fn sys_read(handle: u64, buf: u64, len: u64) -> i64 { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/syscall.rs | +13659 fn sys_read(handle: u64, buf: u64, len: u64) -> i64 { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/syscall.rs | +13693 fn sys_read(handle: u64, buf: u64, len: u64) -> i64 { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/syscall.rs | +13701 fn sys_read(handle: u64, buf: u64, len: u64) -> i64 { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/syscall.rs | +30070 fn sys_pathio(nr: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> i64 { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/syscall.rs | +30746 fn sys_pathread(a0: u64, a1: u64, a2: u64, a3: u64) -> i64 { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/syscall.rs | +30939 pub fn path_write_as(path: &str, flags: u16, off: u64, data: &[u8], wh | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/syscall.rs | +30953 pub fn path_write_as(path: &str, flags: u16, off: u64, data: &[u8], wh | save | left | - | path_write_as TRUNC through put_file; base truncate-in-place kept, unreadable stat no longer creates, a refused write after the truncate is said "may be cut" |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/arch/x86_64/syscall.rs | +32625 pub fn slot_gen(row: usize) -> u64 { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/drivers/block.rs | +1221 pub fn evaluate_boot_medium_once() { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/drivers/block.rs | +1235 pub fn evaluate_boot_medium_once() { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/drivers/block.rs | +3815 pub fn pin_boot_medium_once() { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/appres.rs | +286 fn publish_doctypes(mt: &MountTable, app: &App) { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/assoc.rs | +227 pub fn seed_in(mt: &MountTable) -> Result<(usize, usize), VfsError> { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/assoc.rs | +258 pub fn seed_in(mt: &MountTable) -> Result<(usize, usize), VfsError> { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/bootdisk.rs | +2511 pub fn ahciboot_selftest() { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/fat.rs | +955 fn write_sectors(source: BlockSource, lba: u64, buf: &[u8]) -> Result< | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/fat.rs | +1684 pub fn mount_source(source: BlockSource) -> Result<FatFs, FatError> { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/fat.rs | +1704 pub fn mount_source(source: BlockSource) -> Result<FatFs, FatError> { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/fat.rs | +1716 pub fn mount_source(source: BlockSource) -> Result<FatFs, FatError> { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/fat.rs | +1813 fn mbr_volume_starts(sec: &[u8; SECTOR_SIZE], dev_blocks: u64) -> allo | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/fat.rs | +1826 pub fn volume_serials(source: BlockSource) -> alloc::vec::Vec<u32> { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/fat.rs | +1849 pub fn volume_serials(source: BlockSource) -> alloc::vec::Vec<u32> { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/fat.rs | +1914 pub fn locate_boot_volume(serial: u32) -> Option<BlockSource> { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/fat.rs | +2018 fn push_unique(out: &mut alloc::vec::Vec<u32>, v: u32) { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/fat.rs | +2038 fn scan_gpt(dev_blocks: u64, source: BlockSource) -> Result<FatFs, Fat | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/fat.rs | +2054 fn scan_gpt(dev_blocks: u64, source: BlockSource) -> Result<FatFs, Fat | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/fat.rs | +2068 fn gpt_volume_spans(dev_blocks: u64, source: BlockSource) -> alloc::ve | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/fat.rs | +2116 fn gpt_volume_spans(dev_blocks: u64, source: BlockSource) -> alloc::ve | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/fat.rs | +7027 impl FatFs { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/fat.rs | +7037 impl FatFs { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/fat.rs | +7059 impl FatFs { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/fat.rs | +7116 pub fn preemptoff_span_probe() -> ((bool, bool), (bool, bool)) { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/holocron.rs | +677 pub fn clear() { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/holocron.rs | +944 pub fn load_once() { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/holocron.rs | +1790 fn seat_read(leaf: &str, out: &mut alloc::vec::Vec<u8>) -> Result<(),  | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/holocron.rs | +1798 fn seat_read(leaf: &str, out: &mut alloc::vec::Vec<u8>) -> Result<(),  | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/rootacl.rs | +294 pub fn store_file_refused(mt: &MountTable, path: &str) -> Option<Strin | read | left | - | fails open (review D8); replaced by 73bedbfee three-answer form in L4 |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/sysleaf.rs | +27 pub fn active() -> bool { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/sysleaf.rs | +49 fn stamp_kernel(id: u64) -> bool { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/sysleaf.rs | +77 pub fn read(leaf: &str, max: usize) -> Leaf { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/trash.rs | +69 use trash_core::{join, leaf, parent}; | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/trash.rs | +113 impl TrashFs for Mt { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/trash.rs | +472 pub fn empty_counted() -> Result<(usize, u64, u64), String> { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/unafs.rs | +3066 pub mod splitread { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/unafs.rs | +3114 pub mod splitread { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/users.rs | +505 fn map_fat(e: FatError) -> UsersError { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/users.rs | +562 fn try_load() -> Result<(), FatError> { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/users.rs | +611 fn try_load() -> Result<(), FatError> { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/users.rs | +619 fn flush(t: &mut Table) -> Result<(), UsersError> { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/users.rs | +3323 fn boot80_root_and_seed() { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/users.rs | +3607 fn seat_with(t: &mut Table) -> u8 { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/users.rs | +4145 fn keyboot_seal(password: &[u8], kdf: ::unafs::KdfParams) -> Option<Re | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/vfs.rs | +591 impl MountTable { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/vfs.rs | +615 impl MountTable { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/vfs.rs | +1628 impl NativeBackend { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/vfs.rs | +1761 impl VfsBackend for NativeBackend { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/vfs.rs | +1790 impl VfsBackend for NativeBackend { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/vfs.rs | +1801 impl VfsBackend for NativeBackend { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/vfs.rs | +1816 impl VfsBackend for NativeBackend { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/vfs.rs | +1833 impl VfsBackend for NativeBackend { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/vfs.rs | +2137 impl VfsBackend for NativeBackend { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/vfs.rs | +2151 impl VfsBackend for NativeBackend { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/vfs.rs | +4004 fn el0_session_home() -> Option<String> { | save | left | - | put_file / put_fresh write-new-then-swap and the put_file_atomic hunk; base unlink-then-create kept, plus: unreadable stat is the error (read side) and put_file_said says `cut` (honesty) |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/vfs.rs | +4077 impl MountTable { | save | left | - | put_file / put_fresh write-new-then-swap and the put_file_atomic hunk; base unlink-then-create kept, plus: unreadable stat is the error (read side) and put_file_said says `cut` (honesty) |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/vfs.rs | +4090 impl MountTable { | save | left | - | put_file / put_fresh write-new-then-swap and the put_file_atomic hunk; base unlink-then-create kept, plus: unreadable stat is the error (read side) and put_file_said says `cut` (honesty) |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/fs/vfs.rs | +4154 impl MountTable { | shared | taken, changed | L1 bebaf7b11 | tail block: the retry, permits, read_whole, native_miss taken; BUSYREAD replace leg -> overwrite leg (base put_file still overwrites) |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/install/partition.rs | +621 pub fn mint_grant( | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/install/partition.rs | +632 fn sata_boot_verdict(port: u8) -> &'static str { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/install/selfguard.rs | +90 pub enum Verdict { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/install/selfguard.rs | +147 fn signature(live: &[Cd]) -> u64 { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/install/selfguard.rs | +156 fn scan(cache: &mut Option<(u64, alloc::vec::Vec<Cand>)>) { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/install/selfguard.rs | +189 fn scan(cache: &mut Option<(u64, alloc::vec::Vec<Cand>)>) { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/install/selfguard.rs | +215 fn scan(cache: &mut Option<(u64, alloc::vec::Vec<Cand>)>) { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/install/selfguard.rs | +252 pub fn classify(id: BlockDeviceId) -> Verdict { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/install/selfguard.rs | +292 pub fn live_media_leg() { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/install/selfguard.rs | +330 pub fn live_media_leg() { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/install/selfguard.rs | +365 pub fn decide(boot: Option<u32>, serials: &[u32]) -> Verdict { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/install/selfguard.rs | +417 pub fn selftest() { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/install/selfguard.rs | +429 pub fn selftest() { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/install/selfguard.rs | +457 pub fn selftest() { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/install/selfguard.rs | +715 fn census(cands: &[Cand], boot: Option<u32>) { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/prefs.rs | +180 pub fn legacy_path() -> String { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/prefs.rs | +232 static WATCH_MS: core::sync::atomic::AtomicU64 = core::sync::atomic::A | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/prefs.rs | +301 fn parse_said(p: &str, text: &[u8]) -> Result<PrefTree, prefs_core::Pa | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/prefs.rs | +319 fn domains_on_volume() -> Vec<String> { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/prefs.rs | +347 fn read_domain(d: &str) -> Result<Option<PrefTree>, ()> { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/prefs.rs | +365 fn load() { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/prefs.rs | +475 fn watch_task(_cpu: usize) { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/prefs.rs | +550 pub fn snapshot() -> PrefTree { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/prefs.rs | +1059 fn settingsfiles_selftest() { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/prefs.rs | +1880 fn machine_mirror(ns: &str, k: &str, v: Option<&PrefValue>) { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/selfdiag.rs | +67 pub(crate) fn mkdirs(mt: &MountTable, p: &str, who: &str) -> Result<() | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/selfdiag.rs | +148 pub fn path_fulfil(nr: u64, inb: &[u8], caller: &str, cap: usize) -> R | save | taken, changed | L1 bebaf7b11 | comment only: says put_file is still unlink-then-create |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/sync.rs | +192 impl<T: ?Sized + core::fmt::Display, R> core::fmt::Display for MutexGu | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/sync.rs | +1728 mod reg { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/tests.rs | +235 fn ensure_unafsx86() { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/crates/kernel/src/video/instgui.rs | +225 fn devices(out: &mut [Option<Row>; 2]) -> usize { | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/libs/fs/wholefile_core/Cargo.toml | +1  | read | taken | L1 bebaf7b11 |  |
| ebaf87320 | exec-busykernel | unaos/libs/fs/wholefile_core/src/lib.rs | +1  | read | taken | L1 bebaf7b11 |  |
| 97fbea542 | exec-busykernel | unaos/crates/kernel/src/fs/trash.rs | +120 impl TrashFs for Mt { | read | taken | L1 bebaf7b11 |  |
| 97fbea542 | exec-busykernel | unaos/crates/kernel/src/prefs.rs | +187 fn read_got(p: &str) -> Result<Option<Vec<u8>>, crate::fs::vfs::VfsErr | read | taken | L1 bebaf7b11 |  |
| 97fbea542 | exec-busykernel | unaos/crates/kernel/src/prefs.rs | +305 fn domains_on_volume() -> Result<Vec<String>, crate::fs::vfs::VfsError | read | taken | L1 bebaf7b11 |  |
| 72efad0b5 | exec-busykernel | unaos/crates/kernel/src/fs/vfs.rs | +4188 pub fn is_busy(e: &VfsError) -> bool { | read | taken | L1 bebaf7b11 |  |
| 8e7351cfd | exec-busykernel | docs/dev/LEDGER.md | +1435 Status enum (a cell BEGINS with one of): 'open' · 'fixed-unflown' · 'f | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 8e7351cfd | exec-busykernel | docs/dev/QUEUE.md | +203 file lists JOBS, ranked, and a ledger row that is a record rather than | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 8e7351cfd | exec-busykernel | docs/dev/evidence/wave36-local/busykernel/design.md | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 8e7351cfd | exec-busykernel | docs/dev/evidence/wave36-local/busykernel/f3-panic-excerpt.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 8e7351cfd | exec-busykernel | docs/dev/evidence/wave36-local/busykernel/gates-ebaf87320.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 8e7351cfd | exec-busykernel | docs/dev/evidence/wave36-local/busykernel/host-tests.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 8e7351cfd | exec-busykernel | docs/dev/evidence/wave36-local/busykernel/index.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 8e7351cfd | exec-busykernel | docs/dev/evidence/wave36-local/busykernel/lineneutral.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 8e7351cfd | exec-busykernel | docs/dev/evidence/wave36-local/busykernel/run-f1.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 8e7351cfd | exec-busykernel | docs/dev/evidence/wave36-local/busykernel/run-f2.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 8e7351cfd | exec-busykernel | docs/dev/evidence/wave36-local/busykernel/run-f3.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 8e7351cfd | exec-busykernel | docs/dev/evidence/wave36-local/busykernel/run-m1.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| a6a926482 | exec-busykernel | docs/dev/evidence/wave36-local/busykernel/check.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-aether/src/chrome.rs | +70  | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-aether/src/chrome.rs | +248 pub struct Chrome { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-aether/src/chrome.rs | +288 impl Chrome { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-aether/src/chrome.rs | +382 impl Chrome { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-aether/src/chrome.rs | +392 impl Chrome { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-aether/src/chrome.rs | +505 pub fn start(app: &mut App, page: &Page) { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-aether/src/chrome.rs | +525 pub fn start(app: &mut App, page: &Page) { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-aether/src/chrome.rs | +820 fn bookmark(app: &mut App, page: &Page) { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-aether/src/chrome.rs | +869 pub fn download(app: &mut App, path: &str, how: &[u8]) { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-aether/src/main.rs | +458 fn fetch(path: &str) -> Result<(Vec<u8>, String), i64> { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-aether/src/main.rs | +789 pub extern "C" fn _start() -> ! { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-aether/src/pdf.rs | +19  | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-aether/src/pdf.rs | +58 pub fn is_pdf(ctype: &str, bytes: &[u8]) -> bool { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-aether/src/store.rs | +16  | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-aether/src/store.rs | +51 pub fn home() -> Result<String, i64> { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-aether/src/sys.rs | +5  | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-aether/src/sys.rs | +67 pub fn exit(code: u64) -> ! { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-aether/src/txt.rs | +92 pub fn load() -> (Txt, Option<Why>) { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-diag/src/main.rs | +43 static HEAP: vein_ring3::heap::Heap = vein_ring3::heap::Heap::sbrk(); | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-diag/src/main.rs | +107 fn hdr(b: &mut [u8], path: &str, flags: u16, off: u64) -> usize { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-diag/src/main.rs | +605 fn apply_patch(req: &mut [u8], outb: &mut [u8; PATH_IO_MAX], scratch:  | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-holocron/src/main.rs | +53 use holocron_core::wire::{self, status, Request, RingState}; | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-holocron/src/main.rs | +203 fn whoami() -> Option<Who> { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-holocron/src/main.rs | +228 fn path_req(path: &str, flags: u16, offset: u64, data: &[u8]) -> Optio | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-lumen/src/main.rs | +259 struct Hist { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-lumen/src/main.rs | +374 static mut APP: App = App { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-lumen/src/main.rs | +1202 fn hist_path(seq: u32, out: &mut [u8; 300]) -> usize { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-lumen/src/main.rs | +1275 fn hist_load(seq: u32) -> bool { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-lumen/src/main.rs | +1304 fn hist_load(seq: u32) -> bool { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-lumen/src/main.rs | +1416 fn hist_put_setting(s: Setting, v: &[u8]) { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-lumen/src/main.rs | +1456 fn hist_put_setting(s: Setting, v: &[u8]) { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-lumen/src/main.rs | +1514 fn hist_init() { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-lumen/src/main.rs | +1708 fn deep_search() { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-lumen/src/main.rs | +1753 fn command(cmd: &[u8]) { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-lumen/src/txt.rs | +54 pub struct Txt { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-lumen/src/txt.rs | +66 impl Why { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-lumen/src/txt.rs | +74 impl Why { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-midden/src/fsio.rs | +8  | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-midden/src/fsio.rs | +71 fn path_req(path: &str, flags: u16, offset: u64, data: &[u8]) -> Optio | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-midden/src/main.rs | +460 impl App { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-midden/src/txt.rs | +39 pub struct Txt { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-midden/src/txt.rs | +51 impl Why { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-midden/src/txt.rs | +60 impl Why { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-stria/src/main.rs | +252 fn refuse(reason: String, say: String) -> Refusal { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-stria/src/sys.rs | +1  | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-stria/src/sys.rs | +68 pub fn exit(code: u64) -> ! { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-una/src/fs.rs | +30 pub const CAT_MAX: usize = 64 * 1024; | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-una/src/fs.rs | +111 fn path_req(path: &str, flags: u16, offset: u64, data: &[u8]) -> Optio | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-una/src/fs.rs | +354 impl trash_core::TrashFs for PathTrash { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-una/src/txt.rs | +36 pub struct Txt { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-una/src/txt.rs | +48 impl Why { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/crates/user-una/src/txt.rs | +57 impl Why { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/libs/sys/vein_core/src/gemini.rs | +133 pub fn plan(key: KeyState, verify: Verify) -> Plan { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/libs/sys/vein_core/src/prefs.rs | +102 pub enum KeyState { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/libs/sys/vein_core/src/prefs.rs | +113 impl KeyState { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/libs/sys/vein_core/src/prefs.rs | +142 pub enum Reason { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/libs/sys/vein_core/src/prefs.rs | +156 impl Reason { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/libs/sys/vein_core/src/prefs.rs | +186 pub fn plan(p: ProviderPref, ep: Option<&Endpoint<'_>>, key: KeyState, | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/libs/sys/vein_core/src/prefs.rs | +218 mod tests { | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/libs/sys/vein_ring3/src/files.rs | +14  | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/libs/sys/vein_ring3/src/files.rs | +117 fn path_req(path: &[u8], flags: u16, offset: u64, data: &[u8], req: &m | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/libs/sys/vein_ring3/src/files.rs | +617 pub fn append(f: Files, path: &[u8], offset: u64, create: bool, data:  | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/libs/sys/vein_ring3/src/key.rs | +6  | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/libs/sys/vein_ring3/src/trust.rs | +3  | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/libs/sys/vein_ring3/src/trust.rs | +11  | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/libs/sys/vein_ring3/src/trust.rs | +64 const _: () = assert!(INTERS_PATH.len() <= SYS_OPEN_NAME_MAX); | read | taken | L2 bfad309e3 |  |
| 03c87a1f9 | exec-busyapps | unaos/libs/sys/vein_ring3/src/trust.rs | +168 pub fn parse(text: &[u8]) -> Result<(TrustStore, LoadReport), TrustFai | read | taken | L2 bfad309e3 |  |
| 8fd538a85 | exec-busyapps | docs/dev/LEDGER.md | +1435 Status enum (a cell BEGINS with one of): 'open' · 'fixed-unflown' · 'f | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 8fd538a85 | exec-busyapps | docs/dev/QUEUE.md | +89 file lists JOBS, ranked, and a ledger row that is a record rather than | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 8fd538a85 | exec-busyapps | docs/dev/evidence/wave36-local/busyapps/design.md | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 8fd538a85 | exec-busyapps | docs/dev/evidence/wave36-local/busyapps/gates.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 8fd538a85 | exec-busyapps | docs/dev/evidence/wave36-local/busyapps/host.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 8fd538a85 | exec-busyapps | docs/dev/evidence/wave36-local/busyapps/index.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 8fd538a85 | exec-busyapps | docs/dev/evidence/wave36-local/busyapps/run-q1.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| eadd4e784 | exec-busyapps | docs/dev/evidence/wave36-local/busyapps/check.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 3c8b5681a | exec-busyjoin | docs/dev/LEDGER.md | +1435 Status enum (a cell BEGINS with one of) | docs | left | - | merge: LEDGER rows only; fresh row SR10244 |
| bcbb433d1 | exec-busyjoin | Cargo.lock | +5434 dependencies = [ | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | handlers/matrix/src/trash.rs | +128 impl<D: BlockDevice> TrashFs for Vault<'_, D> { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | handlers/matrix/src/trash.rs | +186 impl<D: BlockDevice + Send> TrashStore for VaultTrash<D> { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/aether.rs | +176 pub fn selftest() { | save | left | - | FILESJOIN witness |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/aether.rs | +459 fn boot_held() -> bool { | save | left | - | FILESJOIN witness |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/fs/bootdisk.rs | +596 pub fn survey() -> Survey { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/fs/bootdisk.rs | +967 fn walk_and_witness() -> Survey { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/fs/bootdisk.rs | +987 fn walk_and_witness() -> Survey { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/fs/bootdisk.rs | +1119 fn walk_rows( | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/fs/bootdisk.rs | +1156 fn window_offset_in(fs: &FatFs, de: &DirEntry) -> Option<u32> { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/fs/bootdisk.rs | +1198 fn offset_of(fs: &FatFs, de: &DirEntry, addr: usize, len: usize) -> Op | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/fs/bootdisk.rs | +1236 fn offset_of(fs: &FatFs, de: &DirEntry, addr: usize, len: usize) -> Op | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/fs/bootdisk.rs | +1253 fn compare_window(fs: &FatFs, de: &DirEntry, file_off: u32) -> bool { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/fs/bootdisk.rs | +3139 fn keyheld_unafs(src: BlockSource) -> &'static str { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/fs/fat.rs | +7141 impl FatFs { | read | taken, changed | L3 2f5b6a4db | NoMemory -> Unsupported (review D6) replaced by 73bedbfee NoMemory -> FatError::NoMemory (+ prtscr / firmware match arms) |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/fs/trash.rs | +117 impl TrashFs for Mt { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/fs/trash.rs | +167 fn log(op: &str, path: &str, r: &Result<(), String>) { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/fs/vfs.rs | +4189 pub fn is_busy(e: &VfsError) -> bool { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/fs/vfs.rs | +4298 impl MountTable { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/fs/vfs.rs | +4337 fn inject_hit(path: &str) -> bool { | save | left | - | any-task injection exists only for FILESJOIN |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/fs/vfs.rs | +4430 fn busyread_body() { | save | left | - | any-task injection exists only for FILESJOIN |
| bcbb433d1 | exec-busyjoin | unaos/crates/kernel/src/lumen.rs | +38 fn session() -> (&'static str, KeyState) { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-aether/Cargo.lock | +177 dependencies = [ | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-aether/Cargo.lock | +193 dependencies = [ | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-aether/src/main.rs | +742 fn overlay(app: &App, page: &Page, cv: &mut paint::Canvas, fonts: &txt | save | left | - | FILESJOIN witness |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-aether/src/main.rs | +1590 fn justify_paint(tree: &style::Tree, fonts: &txt::Fonts, w: i32, h: i3 | save | left | - | FILESJOIN witness |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-aether/src/store.rs | +16  | save | left | - | switch to save_whole / commit_staged; base save kept, refusal says "may be cut" (L3 honesty lines) |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-aether/src/store.rs | +63 pub fn exists(path: &str) -> Result<bool, i64> { | save | left | - | switch to save_whole / commit_staged; base save kept, refusal says "may be cut" (L3 honesty lines) |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-diag/Cargo.lock | +51 dependencies = [ | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-diag/src/main.rs | +43 static HEAP: vein_ring3::heap::Heap = vein_ring3::heap::Heap::sbrk(); | save | left | - | switch to save_whole / commit_staged; base save kept, refusal says "may be cut" (L3 honesty lines) |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-diag/src/main.rs | +132 fn pwrite1(req: &mut [u8], path: &str, flags: u16, off: u64, data: &[u | save | left | - | switch to save_whole / commit_staged; base save kept, refusal says "may be cut" (L3 honesty lines) |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-diag/src/main.rs | +515 pub extern "C" fn _start() -> ! { | save | left | - | switch to save_whole / commit_staged; base save kept, refusal says "may be cut" (L3 honesty lines) |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-diag/src/main.rs | +533 pub extern "C" fn _start() -> ! { | save | left | - | switch to save_whole / commit_staged; base save kept, refusal says "may be cut" (L3 honesty lines) |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-diag/src/main.rs | +552 fn apply_patch(req: &mut [u8], outb: &mut [u8; PATH_IO_MAX], scratch:  | save | left | - | switch to save_whole / commit_staged; base save kept, refusal says "may be cut" (L3 honesty lines) |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-diag/src/main.rs | +580 fn apply_patch(req: &mut [u8], outb: &mut [u8; PATH_IO_MAX], scratch:  | save | left | - | switch to save_whole / commit_staged; base save kept, refusal says "may be cut" (L3 honesty lines) |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-holocron/Cargo.lock | +43 dependencies = [ | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-holocron/src/main.rs | +52 use holocron_core::service::{Holocron, SessionStore, Store, StoreError | save | left | - | switch to save_whole / commit_staged; base save kept, refusal says "may be cut" (L3 honesty lines) |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-holocron/src/main.rs | +246 fn read_all(path: &str, flags: u16) -> Result<Option<Vec<u8>>, StoreEr | save | left | - | switch to save_whole / commit_staged; base save kept, refusal says "may be cut" (L3 honesty lines) |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-lumen/Cargo.lock | +68 dependencies = [ | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-lumen/src/main.rs | +1432 fn hist_put_setting(s: Setting, v: &[u8]) { | save | left | - | switch to save_whole / commit_staged; base save kept, refusal says "may be cut" (L3 honesty lines) |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-midden/Cargo.lock | +71 dependencies = [ | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-midden/src/fsio.rs | +57 pub fn resolve(cwd: &str, p: &str) -> String { | shared | taken, changed | L3 2f5b6a4db | write_at on files::append taken (a short answer no longer counted whole); save_whole / whole_size left |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-midden/src/fsio.rs | +84 pub fn read_file(path: &str) -> Result<Vec<u8>, i64> { | shared | taken, changed | L3 2f5b6a4db | write_at on files::append taken (a short answer no longer counted whole); save_whole / whole_size left |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-midden/src/main.rs | +94 use alloc::collections::VecDeque; | save | left | - | switch to save_whole / commit_staged; base save kept, refusal says "may be cut" (L3 honesty lines) |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-midden/src/main.rs | +455 impl App { | save | left | - | switch to save_whole / commit_staged; base save kept, refusal says "may be cut" (L3 honesty lines) |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-midden/src/main.rs | +474 impl App { | save | left | - | switch to save_whole / commit_staged; base save kept, refusal says "may be cut" (L3 honesty lines) |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-midden/src/main.rs | +1252 impl App { | save | left | - | switch to save_whole / commit_staged; base save kept, refusal says "may be cut" (L3 honesty lines) |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-net/Cargo.lock | +46 dependencies = [ | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-stria/Cargo.lock | +67 name = "vein_ring3" | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-stria/Cargo.lock | +81 dependencies = [ | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-una/Cargo.lock | +111 dependencies = [ | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-una/Cargo.lock | +121 dependencies = [ | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-una/src/fs.rs | +9  | save | left | - | write_file through save_whole left (base loop kept, refusal says "may be cut") |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-una/src/fs.rs | +135 pub fn read_file(path: &str, max: usize, strict: bool) -> Result<Vec<u | save | left | - | write_file through save_whole left (base loop kept, refusal says "may be cut") |
| bcbb433d1 | exec-busyjoin | unaos/crates/user-una/src/fs.rs | +332 impl trash_core::TrashFs for PathTrash { | read | taken | L3 2f5b6a4db | trash read_file three answers |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/trash_core/src/lib.rs | +67 pub trait TrashFs { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/trash_core/src/lib.rs | +223 pub fn render_index(es: &[Entry]) -> String { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/trash_core/src/lib.rs | +349 pub fn trash(fs: &mut impl TrashFs, cx: &Ctx, path: &str) -> Result<St | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/trash_core/tests/core.rs | +20 struct Mem { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/trash_core/tests/core.rs | +122 impl TrashFs for Mem { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/trash_core/tests/core.rs | +174 fn attrs_store_trash_rename_restore_empty() { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/trash_core/tests/core.rs | +185 fn attrs_store_trash_rename_restore_empty() { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/trash_core/tests/core.rs | +202 fn attrs_store_scoped_to_this_users_trash() { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/trash_core/tests/core.rs | +212 fn index_store_fat_shape() { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/trash_core/tests/core.rs | +277 fn restore_refuses_occupied_or_gone_origin() { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/wholefile_core/Cargo.toml | +3 name = "wholefile_core" | shared | taken, changed | L3 2f5b6a4db | description / comment drop the save rule |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/wholefile_core/src/lib.rs | +3  | shared | taken, changed | L3 2f5b6a4db | read rule + retry (Option clock, NoMemory, Size, fill_at, read_to_end, read_into) and their tests taken; save section (save_whole, begin_stage, commit_stage, side_check, SaveFs, suffixes) and its tests left; header reworded |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/wholefile_core/src/lib.rs | +34 use alloc::vec::Vec; | shared | taken, changed | L3 2f5b6a4db | read rule + retry (Option clock, NoMemory, Size, fill_at, read_to_end, read_into) and their tests taken; save section (save_whole, begin_stage, commit_stage, side_check, SaveFs, suffixes) and its tests left; header reworded |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/wholefile_core/src/lib.rs | +218 impl<E, F: FnMut(u64, usize) -> Result<Vec<u8>, E>> WholeSource for Fn | shared | taken, changed | L3 2f5b6a4db | read rule + retry (Option clock, NoMemory, Size, fill_at, read_to_end, read_into) and their tests taken; save section (save_whole, begin_stage, commit_stage, side_check, SaveFs, suffixes) and its tests left; header reworded |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/wholefile_core/src/lib.rs | +250 pub struct Budget { | shared | taken, changed | L3 2f5b6a4db | read rule + retry (Option clock, NoMemory, Size, fill_at, read_to_end, read_into) and their tests taken; save section (save_whole, begin_stage, commit_stage, side_check, SaveFs, suffixes) and its tests left; header reworded |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/wholefile_core/src/lib.rs | +263 pub struct Retried<R> { | shared | taken, changed | L3 2f5b6a4db | read rule + retry (Option clock, NoMemory, Size, fill_at, read_to_end, read_into) and their tests taken; save section (save_whole, begin_stage, commit_stage, side_check, SaveFs, suffixes) and its tests left; header reworded |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/wholefile_core/src/lib.rs | +279 pub fn retry_busy<T, E>( | shared | taken, changed | L3 2f5b6a4db | read rule + retry (Option clock, NoMemory, Size, fill_at, read_to_end, read_into) and their tests taken; save section (save_whole, begin_stage, commit_stage, side_check, SaveFs, suffixes) and its tests left; header reworded |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/wholefile_core/src/lib.rs | +566 mod tests { | shared | taken, changed | L3 2f5b6a4db | read rule + retry (Option clock, NoMemory, Size, fill_at, read_to_end, read_into) and their tests taken; save section (save_whole, begin_stage, commit_stage, side_check, SaveFs, suffixes) and its tests left; header reworded |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/wholefile_core/src/lib.rs | +595 mod tests { | shared | taken, changed | L3 2f5b6a4db | read rule + retry (Option clock, NoMemory, Size, fill_at, read_to_end, read_into) and their tests taken; save section (save_whole, begin_stage, commit_stage, side_check, SaveFs, suffixes) and its tests left; header reworded |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/wholefile_core/src/lib.rs | +610 mod tests { | shared | taken, changed | L3 2f5b6a4db | read rule + retry (Option clock, NoMemory, Size, fill_at, read_to_end, read_into) and their tests taken; save section (save_whole, begin_stage, commit_stage, side_check, SaveFs, suffixes) and its tests left; header reworded |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/wholefile_core/src/lib.rs | +668 mod tests { | shared | taken, changed | L3 2f5b6a4db | read rule + retry (Option clock, NoMemory, Size, fill_at, read_to_end, read_into) and their tests taken; save section (save_whole, begin_stage, commit_stage, side_check, SaveFs, suffixes) and its tests left; header reworded |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/wholefile_core/src/lib.rs | +745 mod tests { | shared | taken, changed | L3 2f5b6a4db | read rule + retry (Option clock, NoMemory, Size, fill_at, read_to_end, read_into) and their tests taken; save section (save_whole, begin_stage, commit_stage, side_check, SaveFs, suffixes) and its tests left; header reworded |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/wholefile_core/src/lib.rs | +761 mod tests { | shared | taken, changed | L3 2f5b6a4db | read rule + retry (Option clock, NoMemory, Size, fill_at, read_to_end, read_into) and their tests taken; save section (save_whole, begin_stage, commit_stage, side_check, SaveFs, suffixes) and its tests left; header reworded |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/wholefile_core/src/lib.rs | +796 mod tests { | shared | taken, changed | L3 2f5b6a4db | read rule + retry (Option clock, NoMemory, Size, fill_at, read_to_end, read_into) and their tests taken; save section (save_whole, begin_stage, commit_stage, side_check, SaveFs, suffixes) and its tests left; header reworded |
| bcbb433d1 | exec-busyjoin | unaos/libs/fs/wholefile_core/src/lib.rs | +837 mod tests { | shared | taken, changed | L3 2f5b6a4db | read rule + retry (Option clock, NoMemory, Size, fill_at, read_to_end, read_into) and their tests taken; save section (save_whole, begin_stage, commit_stage, side_check, SaveFs, suffixes) and its tests left; header reworded |
| bcbb433d1 | exec-busyjoin | unaos/libs/sys/vein_ring3/Cargo.toml | +34 cryptocore = ["tls", "tls_core/cryptocore", "dep:crypto_core"] | shared | taken, changed | L3 2f5b6a4db | description / comment drop the save rule |
| bcbb433d1 | exec-busyjoin | unaos/libs/sys/vein_ring3/src/files.rs | +16  | shared | taken, changed | L3 2f5b6a4db | reader on wholefile_core, ring-3 retry policy, path_write1 identical-request retry taken; PathSave, save_whole, begin_stage, commit_staged, Kept/SaveError, class, side rule on reads (-EEXIST), witness and their tests left |
| bcbb433d1 | exec-busyjoin | unaos/libs/sys/vein_ring3/src/files.rs | +132 fn path_read_flags(path: &[u8], flags: u16, offset: u64, out: &mut [u8 | shared | taken, changed | L3 2f5b6a4db | reader on wholefile_core, ring-3 retry policy, path_write1 identical-request retry taken; PathSave, save_whole, begin_stage, commit_staged, Kept/SaveError, class, side rule on reads (-EEXIST), witness and their tests left |
| bcbb433d1 | exec-busyjoin | unaos/libs/sys/vein_ring3/src/files.rs | +289 fn wipe(b: &mut [u8]) { | shared | taken, changed | L3 2f5b6a4db | reader on wholefile_core, ring-3 retry policy, path_write1 identical-request retry taken; PathSave, save_whole, begin_stage, commit_staged, Kept/SaveError, class, side rule on reads (-EEXIST), witness and their tests left |
| bcbb433d1 | exec-busyjoin | unaos/libs/sys/vein_ring3/src/files.rs | +335 pub struct Stat { | shared | taken, changed | L3 2f5b6a4db | reader on wholefile_core, ring-3 retry policy, path_write1 identical-request retry taken; PathSave, save_whole, begin_stage, commit_staged, Kept/SaveError, class, side rule on reads (-EEXIST), witness and their tests left |
| bcbb433d1 | exec-busyjoin | unaos/libs/sys/vein_ring3/src/files.rs | +352 pub fn stat(path: &[u8]) -> Result<Stat, i64> { | shared | taken, changed | L3 2f5b6a4db | reader on wholefile_core, ring-3 retry policy, path_write1 identical-request retry taken; PathSave, save_whole, begin_stage, commit_staged, Kept/SaveError, class, side rule on reads (-EEXIST), witness and their tests left |
| bcbb433d1 | exec-busyjoin | unaos/libs/sys/vein_ring3/src/files.rs | +427 impl Surface { | shared | taken, changed | L3 2f5b6a4db | reader on wholefile_core, ring-3 retry policy, path_write1 identical-request retry taken; PathSave, save_whole, begin_stage, commit_staged, Kept/SaveError, class, side rule on reads (-EEXIST), witness and their tests left |
| bcbb433d1 | exec-busyjoin | unaos/libs/sys/vein_ring3/src/files.rs | +462 pub fn read_whole(path: &[u8], max: usize) -> Result<Vec<u8>, i64> { | shared | taken, changed | L3 2f5b6a4db | reader on wholefile_core, ring-3 retry policy, path_write1 identical-request retry taken; PathSave, save_whole, begin_stage, commit_staged, Kept/SaveError, class, side rule on reads (-EEXIST), witness and their tests left |
| bcbb433d1 | exec-busyjoin | unaos/libs/sys/vein_ring3/src/files.rs | +537 pub fn read(f: Files, path: &[u8], offset: u64, out: &mut [u8]) -> i64 | shared | taken, changed | L3 2f5b6a4db | reader on wholefile_core, ring-3 retry policy, path_write1 identical-request retry taken; PathSave, save_whole, begin_stage, commit_staged, Kept/SaveError, class, side rule on reads (-EEXIST), witness and their tests left |
| bcbb433d1 | exec-busyjoin | unaos/libs/sys/vein_ring3/src/files.rs | +572 pub fn size(f: Files, path: &[u8], scratch: &mut [u8]) -> i64 { | shared | taken, changed | L3 2f5b6a4db | reader on wholefile_core, ring-3 retry policy, path_write1 identical-request retry taken; PathSave, save_whole, begin_stage, commit_staged, Kept/SaveError, class, side rule on reads (-EEXIST), witness and their tests left |
| bcbb433d1 | exec-busyjoin | unaos/libs/sys/vein_ring3/src/files.rs | +597 pub fn append(f: Files, path: &[u8], offset: u64, create: bool, data:  | shared | taken, changed | L3 2f5b6a4db | reader on wholefile_core, ring-3 retry policy, path_write1 identical-request retry taken; PathSave, save_whole, begin_stage, commit_staged, Kept/SaveError, class, side rule on reads (-EEXIST), witness and their tests left |
| bcbb433d1 | exec-busyjoin | unaos/libs/sys/vein_ring3/src/files.rs | +639 pub fn append(f: Files, path: &[u8], offset: u64, create: bool, data:  | shared | taken, changed | L3 2f5b6a4db | reader on wholefile_core, ring-3 retry policy, path_write1 identical-request retry taken; PathSave, save_whole, begin_stage, commit_staged, Kept/SaveError, class, side rule on reads (-EEXIST), witness and their tests left |
| bcbb433d1 | exec-busyjoin | unaos/libs/sys/vein_ring3/src/files.rs | +653 pub fn exists(f: Files, path: &[u8]) -> Result<bool, i64> { | shared | taken, changed | L3 2f5b6a4db | reader on wholefile_core, ring-3 retry policy, path_write1 identical-request retry taken; PathSave, save_whole, begin_stage, commit_staged, Kept/SaveError, class, side rule on reads (-EEXIST), witness and their tests left |
| bcbb433d1 | exec-busyjoin | unaos/libs/sys/vein_ring3/src/key.rs | +12 use vein_core::prefs::KeyState; | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/libs/sys/vein_ring3/src/trust.rs | +140 fn dec(mut v: u64, out: &mut [u8]) -> usize { | read | taken | L3 2f5b6a4db |  |
| bcbb433d1 | exec-busyjoin | unaos/scripts/specs/x86-aether.spec | +78 FORBID :: AETHER: justify-paint -> FAIL | shared | taken, changed | L3 2f5b6a4db | BUSYREAD row taken (overwrite= + heldlock=); FILESJOIN rows left |
| d0ae5d119 | exec-busyjoin | docs/dev/evidence/wave36-local/busyjoin/design.md | +1  | save | left | - | FILESJOIN witness (its save legs; the read legs had no home without the saver: whole witness left, BUSYREAD/ACCTBUSY carry the kernel read side) |
| d0ae5d119 | exec-busyjoin | docs/dev/evidence/wave36-local/busyjoin/host-tests.txt | +1  | save | left | - | FILESJOIN witness (its save legs; the read legs had no home without the saver: whole witness left, BUSYREAD/ACCTBUSY carry the kernel read side) |
| d0ae5d119 | exec-busyjoin | docs/dev/evidence/wave36-local/busyjoin/lineneutral.txt | +1  | save | left | - | FILESJOIN witness (its save legs; the read legs had no home without the saver: whole witness left, BUSYREAD/ACCTBUSY carry the kernel read side) |
| d0ae5d119 | exec-busyjoin | docs/dev/evidence/wave36-local/busyjoin/mutations.txt | +1  | save | left | - | FILESJOIN witness (its save legs; the read legs had no home without the saver: whole witness left, BUSYREAD/ACCTBUSY carry the kernel read side) |
| d0ae5d119 | exec-busyjoin | unaos/crates/kernel/src/aether.rs | +463 fn boot_held() -> bool { | save | left | - | FILESJOIN witness (its save legs; the read legs had no home without the saver: whole witness left, BUSYREAD/ACCTBUSY carry the kernel read side) |
| d0ae5d119 | exec-busyjoin | unaos/crates/kernel/src/aether.rs | +485 fn filesjoin(img: &[u8]) { | save | left | - | FILESJOIN witness (its save legs; the read legs had no home without the saver: whole witness left, BUSYREAD/ACCTBUSY carry the kernel read side) |
| d0ae5d119 | exec-busyjoin | unaos/crates/kernel/src/fs/vfs.rs | +4434 fn busyread_body() { | save | left | - | FILESJOIN witness (its save legs; the read legs had no home without the saver: whole witness left, BUSYREAD/ACCTBUSY carry the kernel read side) |
| d0ae5d119 | exec-busyjoin | unaos/crates/user-aether/src/main.rs | +1597 fn justify_paint(tree: &style::Tree, fonts: &txt::Fonts, w: i32, h: i3 | save | left | - | FILESJOIN witness (its save legs; the read legs had no home without the saver: whole witness left, BUSYREAD/ACCTBUSY carry the kernel read side) |
| a3605d1b7 | exec-busyjoin | docs/dev/LEDGER.md | +1437 Status enum (a cell BEGINS with one of): 'open' · 'fixed-unflown' · 'f | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| a3605d1b7 | exec-busyjoin | docs/dev/QUEUE.md | +205 file lists JOBS, ranked, and a ledger row that is a record rather than | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| a3605d1b7 | exec-busyjoin | docs/dev/evidence/wave36-local/busyjoin/index.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| a3605d1b7 | exec-busyjoin | docs/dev/evidence/wave36-local/busyjoin/run-r1.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| a3605d1b7 | exec-busyjoin | docs/dev/evidence/wave36-local/busyjoin/run-r2.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| a3605d1b7 | exec-busyjoin | docs/dev/evidence/wave36-local/busyjoin/run-r3.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| c5d757ba4 | exec-busyjoin | docs/dev/evidence/wave36-local/busyjoin/lineneutral.txt | +1  | save | left | - | FILESJOIN witness (its save legs; the read legs had no home without the saver: whole witness left, BUSYREAD/ACCTBUSY carry the kernel read side) |
| c5d757ba4 | exec-busyjoin | unaos/crates/kernel/src/aether.rs | +492 fn filesjoin(img: &[u8]) { | save | left | - | FILESJOIN witness (its save legs; the read legs had no home without the saver: whole witness left, BUSYREAD/ACCTBUSY carry the kernel read side) |
| c5d757ba4 | exec-busyjoin | unaos/crates/kernel/src/aether.rs | +536 fn filesjoin(img: &[u8]) { | save | left | - | FILESJOIN witness (its save legs; the read legs had no home without the saver: whole witness left, BUSYREAD/ACCTBUSY carry the kernel read side) |
| a58def87b | exec-busyjoin | docs/dev/LEDGER.md | +1437 Status enum (a cell BEGINS with one of): 'open' · 'fixed-unflown' · 'f | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| a58def87b | exec-busyjoin | docs/dev/evidence/wave36-local/busyjoin/check.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/arch/x86_64/linuxabi/sys.rs | +131 pub fn stat_full(path: &str) -> Result<(bool, u64), i64> { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/arch/x86_64/linuxabi/sys.rs | +149 fn list_dir(path: &str) -> Result<Vec<(String, bool)>, i64> { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/arch/x86_64/linuxabi/sys.rs | +296 fn fstat(p: &LinuxProc, fd: u64, buf: u64) -> i64 { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/arch/x86_64/linuxabi/sys.rs | +721 fn do_mkdir(p: &LinuxProc, dirfd: i64, path_va: u64) -> i64 { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/arch/x86_64/linuxabi/sys3.rs | +156 fn fd_meta(p: &LinuxProc, fdn: u64) -> Result<(u32, u64, u64), i64> { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/arch/x86_64/linuxabi/vm.rs | +91 impl Vma { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/arch/x86_64/linuxabi/vm.rs | +114 impl Vm { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/arch/x86_64/linuxabi/vm.rs | +337 pub enum Refuse { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/arch/x86_64/linuxabi/vm.rs | +424 impl AddrSpace { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/arch/x86_64/linuxabi/vm.rs | +439 impl AddrSpace { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/arch/x86_64/linuxabi/vm.rs | +610 pub fn fault(cr2: u64, err: u64) -> bool { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/arch/x86_64/linuxabi/vm.rs | +866 pub fn sysinfo_bytes(resident: usize) -> (u64, u64) { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/boot.rs | +77 pub fn phase() -> Phase { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/drivers/ahci.rs | +748 fn bring_up_port(abar: u64, port: u8, cap: u32, next_ix: usize) -> Opt | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/drivers/ahci.rs | +772 fn bring_up_port(abar: u64, port: u8, cap: u32, next_ix: usize) -> Opt | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/drivers/ahci.rs | +808 fn bring_up_port(abar: u64, port: u8, cap: u32, next_ix: usize) -> Opt | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/drivers/ahci.rs | +1278 pub(crate) fn smart_at(port_ix: usize, page: &mut [u8; SECTOR_BYTES])  | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/drivers/block.rs | +1144 const BM_SUBSTITUTED: u8 = 2; | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/drivers/block.rs | +1212 pub fn boot_volume_serial() -> u32 { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/drivers/block.rs | +1221 pub fn evaluate_boot_medium_once() { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/drivers/block.rs | +1236 pub fn evaluate_boot_medium_once() { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/drivers/block.rs | +1276 pub fn default_writable() -> bool { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/attrfacts.rs | +178 fn now_s() -> u64 { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/attrfacts.rs | +213 pub fn refresh_in(mt: &MountTable, path: &str, force: bool) -> Refresh | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/attrfacts.rs | +232 pub fn refresh_in(mt: &MountTable, path: &str, force: bool) -> Refresh | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/attrfacts.rs | +270 pub fn edit_in(mt: &MountTable, path: &str, key: &str, value: AttrValu | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/attrfacts.rs | +389 pub fn selftest() { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/bootdisk.rs | +596 pub fn survey() -> Survey { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/bootdisk.rs | +1289 fn u64le(b: &[u8], o: usize) -> u64 { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/bootdisk.rs | +3170 fn walk_met_busy(b0: u32) -> bool { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/fat.rs | +98 pub enum FatError { | read | taken | L4 9467f77f6 | already in L3 (identical; L3 needed it to build) |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/fat.rs | +4711 pub fn fat_reason(e: FatError) -> &'static str { | read | taken | L4 9467f77f6 | already in L3 (identical; L3 needed it to build) |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/fat.rs | +7141 impl FatFs { | read | taken | L4 9467f77f6 | already in L3 (identical; L3 needed it to build) |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/jobs.rs | +522 fn record_of(kv: Vec<(String, AttrValue)>, body: String) -> Option<job | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/jobs.rs | +534 fn owed(mt: &MountTable) -> (String, Vec<String>) { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/jobs.rs | +600 fn next_read(n: usize, track: &str, on_worker: bool) -> Vec<String> { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/rootacl.rs | +281 fn machine_store_leg(mt: &MountTable) -> bool { | read | taken | L4 9467f77f6 | conflict with L1 (base form) resolved to this side |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/unafs.rs | +6358 pub mod execread { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +508 fn map_fat(e: FatError) -> UsersError { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +552 fn write_root_file(fs: &FatFs, leaf: &str, data: &[u8]) -> Result<(),  | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +583 fn try_load() -> Result<(), FatError> { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +774 fn create_row(name: &[u8], password: Option<&[u8]>) -> Result<u32, Use | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +842 pub fn verify(name: &[u8], password: &[u8]) -> bool { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +1276 pub fn service() { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +1296 pub fn service() { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +1589 pub fn delete_user(name: &[u8]) -> Result<u32, UsersError> { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +1631 fn create_user_legacy(name: &[u8], password: &[u8]) -> Result<u32, Use | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +1952 pub fn boot_session(desktop: bool) { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +2975 pub fn login_usermgmt_fixture() { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +3007 pub fn stage_of_store() -> BootStage { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +3022 pub fn stage_resolved() -> bool { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +3041 fn stage_witness(why: &str) { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +3062 fn stage_publish(st: BootStage, why: &str) { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +3173 pub fn installer_root_password_set() { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +3393 fn mark_admin(name: &[u8]) { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +3578 pub fn seat_on_root() { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +3595 pub fn seat_word() -> &'static str { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +3639 fn seat_with(t: &mut Table) -> u8 { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +4146 fn keyboot_seal(password: &[u8], kdf: ::unafs::KdfParams) -> Option<Re | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/vfs.rs | +819 impl MountTable { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/vfs.rs | +836 impl MountTable { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/vfs.rs | +4215 static PERMITS: [core::sync::atomic::AtomicU64; 16] = [const { core::s | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/vfs.rs | +4231 fn permitted(tid: u64) -> bool { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/vfs.rs | +4322 pub fn pause_terms() -> PauseTerms { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/vfs.rs | +4336 fn busy_pause() -> bool { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/vfs.rs | +4352 fn busy_pause() -> bool { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/vfs.rs | +4442 fn inject_clear() { | read | taken, changed | L4 9467f77f6 | held-lock leg taken on top of the overwrite leg (conflict) |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/vfs.rs | +4479 fn busyread_body() { | read | taken, changed | L4 9467f77f6 | held-lock leg taken on top of the overwrite leg (conflict) |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/fs/vfs.rs | +4510 fn busyread_body() { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/install/abimage.rs | +167 pub fn kelf_record() -> Option<Vec<u8>> { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/install/ahciroot.rs | +44 static ROOT_NONE: AtomicBool = AtomicBool::new(false); | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/install/ahciroot.rs | +94 pub fn ensure_root_grant() -> Option<u8> { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/install/ahciroot.rs | +248 pub fn ahciw_selftest() { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/lumen.rs | +49 fn session() -> (&'static str, KeyState) { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/prefs.rs | +190 fn read_got(p: &str) -> Result<Option<Vec<u8>>, crate::fs::vfs::VfsErr | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/prefs.rs | +1919 fn machine_mirror(ns: &str, k: &str, v: Option<&PrefValue>) { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/sync.rs | +91 impl<T: ?Sized> Mutex<T> { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/sync.rs | +105 impl<T: ?Sized> Mutex<T> { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/sync.rs | +155 impl<T: ?Sized, R> Drop for MutexGuard<'_, T, R> { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/video/login.rs | +163 enum State { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/video/login.rs | +494 fn repaint() { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/video/login.rs | +668 pub fn open_create_user() { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/video/login.rs | +712 fn open_as(state: State) { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/video/login.rs | +790 pub fn reopen_after_logout() { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/video/login.rs | +844 pub fn is_open() -> bool { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/video/login.rs | +956 fn heal_if_row_gone() -> bool { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/video/login.rs | +4193 fn veil_reduce_boot() { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/video/prtscr.rs | +804 fn fat_errno(e: FatError) -> &'static str { | read | taken | L4 9467f77f6 | already in L3 (identical; L3 needed it to build) |
| 73bedbfee | exec-busyaccounts | unaos/crates/kernel/src/wifi/firmware.rs | +298 fn reason(e: FatError) -> &'static str { | read | taken | L4 9467f77f6 | already in L3 (identical; L3 needed it to build) |
| 73bedbfee | exec-busyaccounts | unaos/crates/user-aether/src/net.rs | +287 impl fetchseq::Io for Elf<'_> { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/crates/user-net/src/main.rs | +197 pub extern "C" fn _start() -> ! { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/libs/fs/wholefile_core/src/deferred.rs | +1  | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/libs/fs/wholefile_core/src/lib.rs | +29  | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/libs/sys/vein_core/src/prefs.rs | +55 pub enum Verify { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/libs/sys/vein_core/src/prefs.rs | +160 impl Reason { | read | taken | L4 9467f77f6 |  |
| 73bedbfee | exec-busyaccounts | unaos/libs/sys/vein_ring3/src/lib.rs | +288 impl TlsSetup { | read | taken | L4 9467f77f6 |  |
| f3c97bb16 | exec-busyaccounts | unaos/crates/kernel/src/fs/users.rs | +4340 fn acct_verdict(ms: u64) { | read | taken | L4 9467f77f6 |  |
| 64bdd3676 | exec-busyaccounts | docs/SECURITY.md | +507 QEMU and metal witness owed to the fold (ledger B685). | docs | taken, changed | - | its line re-read against what this cut carries; see the docs commit |
| 64bdd3676 | exec-busyaccounts | docs/dev/LEDGER.md | +1438 Status enum (a cell BEGINS with one of): 'open' · 'fixed-unflown' · 'f | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 64bdd3676 | exec-busyaccounts | docs/dev/QUEUE.md | +206 file lists JOBS, ranked, and a ledger row that is a record rather than | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 64bdd3676 | exec-busyaccounts | docs/dev/evidence/wave36-local/busyaccounts/audit.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 64bdd3676 | exec-busyaccounts | docs/dev/evidence/wave36-local/busyaccounts/design.md | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 64bdd3676 | exec-busyaccounts | docs/dev/evidence/wave36-local/busyaccounts/host-tests.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 64bdd3676 | exec-busyaccounts | docs/dev/evidence/wave36-local/busyaccounts/mutations.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 64bdd3676 | exec-busyaccounts | docs/dev/evidence/wave36-local/busyaccounts/run-a1.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 64bdd3676 | exec-busyaccounts | docs/dev/evidence/wave36-local/busyaccounts/run-a2.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 64bdd3676 | exec-busyaccounts | docs/dev/evidence/wave36-local/busyaccounts/run-b0.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 3a665d662 | exec-busyaccounts | docs/dev/evidence/wave36-local/busyaccounts/check.txt | +1  | docs | left | - | source check.txt |
| 3a665d662 | exec-busyaccounts | unaos/arroyo | +208 if [ -n "${UNAOS_PLATFORM:-}" ]; then | read | taken | L4 9467f77f6 |  |
| 873105ceb | exec-busyleft | handlers/matrix/src/trash.rs | +78 impl<D: BlockDevice> Vault<'_, D> { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | handlers/matrix/src/trash.rs | +105 impl<D: BlockDevice> TrashFs for Vault<'_, D> { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | handlers/matrix/src/trash.rs | +123 impl<D: BlockDevice> TrashFs for Vault<'_, D> { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +5484 fn owned_install_persisted( | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +5577 fn owned_access_ok( | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +5670 fn owned_unlink_permitted(dir_lba: u64, dir_off: u32, asid: u64, calle | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +7384 fn sys_write_file(asid: u64, file_id: u64, buf: u64, len: u64) -> i64  | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +9020 use una_abi::O_PUBLIC; | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +9103 fn sys_open(name_ptr: u64, name_len: u64, mode: u64) -> i64 { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +9171 fn sys_open(name_ptr: u64, name_len: u64, mode: u64) -> i64 { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +9288 fn sys_seek(handle: u64, offset: u64) -> i64 { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +9319 fn sys_unlink(handle: u64) -> i64 { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +9441 fn sys_close(handle: u64) -> i64 { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +9464 fn sys_fgrant(file_handle: u64, child_handle: u64, rights: u64) -> i64 | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +9529 fn sys_fgrant(file_handle: u64, child_handle: u64, rights: u64) -> i64 | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +9603 fn sys_fgrant_revoke_2phase( | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +17785 fn native_migrate_from_sidecar(fs: &crate::fs::fat::FatFs) -> usize { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +17814 fn native_migrate_from_sidecar(fs: &crate::fs::fat::FatFs) -> usize { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +17861 fn native_rebuild_into_owned(fs: &crate::fs::fat::FatFs) -> usize { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +17940 fn native_write_grant_row_on( | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +17976 fn native_persist_grants(dir_lba: u64, dir_off: u32) -> bool { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +17994 fn native_persist_grow(dir_lba: u64, dir_off: u32, new_first: u32) ->  | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +18014 fn native_persist_grow(dir_lba: u64, dir_off: u32, new_first: u32) ->  | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +18029 fn native_persist_grow(dir_lba: u64, dir_off: u32, new_first: u32) ->  | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +18046 fn native_persist_rename(dir_lba: u64, dir_off: u32, new_name: &str) - | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +18068 fn atr_maybe_boot_rebuild() { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +18351 fn k1_persist_check() -> u32 { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +18544 fn k1_corrupt_check() -> bool { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +18880 fn k9_parity_check() -> u32 { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +18894 fn k9_parity_check() -> u32 { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +18904 fn k9_parity_check() -> u32 { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +19415 fn k6_migrate_selftest() { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +19429 fn k6_migrate_selftest() { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +19455 fn k6_migrate_selftest() { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +19466 fn k6_migrate_selftest() { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +19998 fn k2_run_program(name: &str, taskname: &'static str, demo_cpu: usize, | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +20135 fn k2_liveenf_launcher(demo_cpu: usize) { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +22691 fn bus_ls(text: &mut alloc::vec::Vec<u8>) -> i64 { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +22711 fn bus_cat(asid: u64, agen: u64, ppid: PrincipalRecord, name: &str, te | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +22735 fn bus_cat(asid: u64, agen: u64, ppid: PrincipalRecord, name: &str, te | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +22758 fn bus_cp(asid: u64, agen: u64, ppid: PrincipalRecord, src: &str, dst: | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +22833 fn bus_cp(asid: u64, agen: u64, ppid: PrincipalRecord, src: &str, dst: | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +22871 fn bus_write(asid: u64, agen: u64, ppid: PrincipalRecord, name: &str,  | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +22964 fn bus_write(asid: u64, agen: u64, ppid: PrincipalRecord, name: &str,  | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +22987 fn bus_rm(asid: u64, agen: u64, ppid: PrincipalRecord, name: &str) ->  | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +23032 fn bus_rm(asid: u64, agen: u64, ppid: PrincipalRecord, name: &str) ->  | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +23052 fn bus_mv(asid: u64, agen: u64, ppid: PrincipalRecord, src: &str, dst: | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +23455 fn bandy_grant_check() { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +24754 fn open_locate( | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +26163 fn sys_pathio(nr: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> i64 { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/arch/aarch64/syscall.rs | +27924 pub fn end_bus_row(row: usize, rgen: u64) -> Option<(u64, usize, &'sta | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/fs/trash.rs | +70 use trash_core::{join, leaf, parent}; | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/fs/trash.rs | +95 impl TrashFs for Mt { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/fs/trash.rs | +159 impl TrashFs for Mt { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/fs/trash.rs | +224 pub fn shell_verb(args: &[&str], console: &mut crate::console::Console | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/fs/trash.rs | +349 pub fn selftest() { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/fs/unafs.rs | +678 fn bind_mount() -> Result<BoundMount, MountError> { #[cfg(all(target_a | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/fs/unafs.rs | +1062 fn acl_file_name(dir_lba: u64, dir_off: u32) -> String { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/fs/unafs.rs | +1234 fn native_acl_stage_row( | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/fs/unafs.rs | +1312 fn native_acl_row_of(fs: &mut KernelUnaFS, id: u64) -> Option<NativeAc | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/fs/unafs.rs | +1338 fn native_acl_row_of(fs: &mut KernelUnaFS, id: u64) -> Option<NativeAc | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/kernel/src/video/quarry/columns.rs | +1209 fn leg_disk() -> Result<Option<(String, String)>, String> { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/user-una/src/fs.rs | +248 fn attr_set(path: &str, key: &str, tag: u8, payload: &[u8]) -> Result< | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/user-una/src/fs.rs | +293 fn query(q: &str) -> Vec<(u64, String)> { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/user-una/src/fs.rs | +301 fn query(q: &str) -> Vec<(u64, String)> { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/crates/user-una/src/fs.rs | +321 impl trash_core::TrashFs for PathTrash { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/trash_core/src/lib.rs | +54 pub enum Attr { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/trash_core/src/lib.rs | +183 pub fn origins(es: &[Entry]) -> Vec<(String, String)> { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/trash_core/src/lib.rs | +231 pub fn render_index(es: &[Entry]) -> String { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/trash_core/src/lib.rs | +240 pub fn entries(fs: &mut impl TrashFs, home: &str) -> Result<Vec<Entry> | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/trash_core/src/lib.rs | +310 pub fn trash(fs: &mut impl TrashFs, cx: &Ctx, path: &str) -> Result<St | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/trash_core/src/lib.rs | +325 pub fn trash(fs: &mut impl TrashFs, cx: &Ctx, path: &str) -> Result<St | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/trash_core/src/lib.rs | +358 pub fn restore(fs: &mut impl TrashFs, home: &str, name: &str) -> Resul | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/trash_core/src/lib.rs | +385 pub fn restore(fs: &mut impl TrashFs, home: &str, name: &str) -> Resul | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/trash_core/src/lib.rs | +404 fn delete_tree(fs: &mut impl TrashFs, path: &str, depth: usize) -> Res | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/trash_core/tests/core.rs | +22 struct Mem { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/trash_core/tests/core.rs | +57 impl Mem { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/trash_core/tests/core.rs | +91 impl TrashFs for Mem { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/trash_core/tests/core.rs | +103 impl TrashFs for Mem { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/trash_core/tests/core.rs | +184 fn keys_are_the_abi_literals() { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/trash_core/tests/core.rs | +195 fn attrs_store_trash_rename_restore_empty() { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/trash_core/tests/core.rs | +205 fn attrs_store_trash_rename_restore_empty() { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/trash_core/tests/core.rs | +222 fn attrs_store_scoped_to_this_users_trash() { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/trash_core/tests/core.rs | +306 fn restore_with_an_unreadable_index_says_so() { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/unafs/src/adapter.rs | +145 impl<S: SectorDevice + ?Sized> SectorDevice for &mut S { | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/unafs/src/adapter.rs | +672 pub fn locate_unafs<S: SectorDevice>( | read | taken | L5 0ee515dcc |  |
| 873105ceb | exec-busyleft | unaos/libs/fs/unafs/tests/adapter.rs | +179 fn sector_device_count_reports_whole_sectors() { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/arch/x86_64/linuxabi/ldso.rs | +84 impl KSpace<'_> { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/appres.rs | +353 pub fn sight_in(mt: &MountTable, path: &str) -> Option<App> { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/appres.rs | +840 fn by_key<'a>(r: &'a [App], key: &str) -> Option<&'a App> { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/apptrust.rs | +141 pub fn foreign_rows(mt: &MountTable, mime: &str) -> Vec<(Registrant, S | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/apptrust.rs | +270 static PENDING: crate::sync::Mutex<Option<(Ask, bool)>> = crate::sync: | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/attrfacts.rs | +209 pub fn refresh_in(mt: &MountTable, path: &str, force: bool) -> Refresh | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/fat.rs | +1686 pub fn mount_source(source: BlockSource) -> Result<FatFs, FatError> { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/fat.rs | +1705 pub fn mount_source(source: BlockSource) -> Result<FatFs, FatError> { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/fat.rs | +1714 pub fn mount_source(source: BlockSource) -> Result<FatFs, FatError> { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/fat.rs | +2016 fn push_unique(out: &mut alloc::vec::Vec<u32>, v: u32) { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/fat.rs | +2032 fn scan_gpt(dev_blocks: u64, source: BlockSource) -> Result<FatFs, Fat | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/fat.rs | +2113 fn gpt_volume_spans(dev_blocks: u64, source: BlockSource) -> Result<al | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/filetype.rs | +114 pub fn saved_text_type(path: &str) -> &'static str { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/filetype.rs | +208 pub fn stamp_as(path: &str, mime: &str) -> bool { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/filetype.rs | +226 pub fn stamp(path: &str) -> bool { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/filetype.rs | +270 pub fn shell_verb(args: &[&str], console: &mut crate::console::Console | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/filetype.rs | +429 pub fn selftest() { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/filetype.rs | +456 fn iso_walk(mt: &MountTable, path: &str, size: u64) -> Option<&'static | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/filetype.rs | +545 pub fn openers_witness(dir: &str, names: &[&str]) { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/fs/rootdisk.rs | +263 impl Programs { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/install/abimage.rs | +72 fn esp(name: &str) -> String { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/install/abimage.rs | +110 fn put(mt: &MountTable, name: &str, bytes: &[u8]) -> Result<(), &'stat | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/install/abimage.rs | +127 fn kelf_of(head: &[u8]) -> Option<u64> { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/install/abimage.rs | +140 pub(crate) trait Esp { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/install/abimage.rs | +167 pub struct Staged { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/install/abimage.rs | +192 fn kelf_put_row(mt: &MountTable, slot: u8, row: Option<&[u8]>) -> Resu | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/install/abimage.rs | +337 pub fn unstage() -> Result<(), &'static str> { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/install/abimage.rs | +358 pub fn note_user_shutdown(action: &str) { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/install/abimage.rs | +375 pub fn desktop_built(pass: bool) { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/install/abimage.rs | +420 pub(crate) enum Healed { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/install/abimage.rs | +440 pub(crate) fn heal_on<E: Esp>(e: &mut E) -> Result<Healed, &'static st | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/install/abimage.rs | +466 fn heal(mt: &MountTable) -> Result<(), &'static str> { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/install/abimage.rs | +481 pub(crate) fn promote_on<E: Esp>(e: &mut E) -> Result<&'static str, &' | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/install/abimage.rs | +541 pub fn selftest() { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/install/abimage.rs | +559 pub fn selftest() { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/install/abimage.rs | +638 pub fn status() -> Status { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/install/abimage.rs | +648 pub fn status() -> Status { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/install/abimage.rs | +668 fn boot_n() -> u64 { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/tests.rs | +2395 pub fn kelf_booted_slot() -> Option<u8> { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/tests.rs | +2454 fn kelfstage_selftest() { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/tests.rs | +2471 fn kelfstage_selftest() { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/tests.rs | +3250 struct RamEsp { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/tests.rs | +3280 impl RamEsp { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/tests.rs | +3382 struct KelfCuts { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/tests.rs | +3429 fn kelfstage_cuts() -> KelfCuts { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/tests.rs | +8787 pub fn root_release(verdict: &str) { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/crates/kernel/src/video/textedit.rs | +475 pub fn save(print: bool) -> Result<(usize, usize, usize), String> { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/libs/sys/ldso_core/src/bin/ldrun.rs | +97 fn prot_of(p: u32) -> i32 { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/libs/sys/ldso_core/src/lib.rs | +90 pub const LOADER_SYMS: [(&[u8], u64); 8] = [ | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/libs/sys/ldso_core/src/lib.rs | +595 impl<F: Clone> Loader<F> { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/libs/sys/ldso_core/src/lib.rs | +641 impl<F: Clone> Loader<F> { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/libs/sys/ldso_core/src/lib.rs | +662 impl<F: Clone> Loader<F> { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/libs/sys/ldso_core/src/lib.rs | +1109 impl<F: Clone> Loader<F> { | read | taken | L5 0ee515dcc |  |
| b12de8c3b | exec-busyleft | unaos/libs/sys/ldso_core/src/lib.rs | +1226 impl<F: Clone> Loader<F> { | read | taken | L5 0ee515dcc |  |
| fff088d3f | exec-busyleft | docs/SECURITY.md | +508 QEMU and metal witness owed to the fold (ledger B685). | docs | taken, changed | L5 0ee515dcc | the BUSYLEFT line, carried in the docs commit (behaviour carried) |
| fff088d3f | exec-busyleft | unaos/crates/kernel/src/fs/apptrust.rs | +145 pub fn foreign_rows(mt: &MountTable, mime: &str) -> Vec<(Registrant, S | read | taken | L5 0ee515dcc |  |
| 154f168d6 | exec-busyleft | unaos/crates/kernel/src/fs/fat.rs | +1691 pub fn mount_source(source: BlockSource) -> Result<FatFs, FatError> { | read | taken | L5 0ee515dcc |  |
| 154f168d6 | exec-busyleft | unaos/crates/kernel/src/fs/fat.rs | +1708 pub fn mount_source(source: BlockSource) -> Result<FatFs, FatError> { | read | taken | L5 0ee515dcc |  |
| 154f168d6 | exec-busyleft | unaos/crates/kernel/src/fs/fat.rs | +2024 fn push_unique(out: &mut alloc::vec::Vec<u32>, v: u32) { | read | taken | L5 0ee515dcc |  |
| ac35bd302 | exec-busyleft | docs/dev/LEDGER.md | +1439 Status enum (a cell BEGINS with one of): 'open' · 'fixed-unflown' · 'f | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| ac35bd302 | exec-busyleft | docs/dev/QUEUE.md | +209 file lists JOBS, ranked, and a ledger row that is a record rather than | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| ac35bd302 | exec-busyleft | docs/dev/evidence/wave36-local/busyleft/design.md | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| ac35bd302 | exec-busyleft | docs/dev/evidence/wave36-local/busyleft/host-tests.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| ac35bd302 | exec-busyleft | docs/dev/evidence/wave36-local/busyleft/left.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| ac35bd302 | exec-busyleft | docs/dev/evidence/wave36-local/busyleft/mutations.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| ac35bd302 | exec-busyleft | docs/dev/evidence/wave36-local/busyleft/runs.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 7002986c5 | exec-busyleft | docs/dev/evidence/wave36-local/busyleft/check.txt | +1  | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |
| 7002986c5 | exec-busyleft | docs/dev/evidence/wave36-local/busyleft/runs.txt | +29 NOT RUN: 'tests kelfstage' (its unreadable leg). It registers only thr | docs | left | - | source evidence / ledger / queue; this re-cut has its own (wave36-local/readside/) |

625 hunks.

## Not in any source commit: what this re-cut added or changed itself

| layer | file | what | why |
|---|---|---|---|
| L1 bebaf7b11 | unaos/crates/kernel/src/fs/vfs.rs | `put_file` keeps unlink-then-create; its stat reads only `NoSuchPath` as absent; `put_file_said` + `PutFail { err, cut }`; the `[vfs] put_file ... may be lost or cut` line | honesty for the base save (sites.txt 1) |
| L1 | unaos/crates/kernel/src/fs/trash.rs | `Mt::write_file` on `put_file_said`: "may be lost or cut" | sites.txt 2 |
| L1 | unaos/crates/kernel/src/arch/x86_64/syscall.rs | `path_write_as` TRUNC: base truncate-in-place restored, `Err(NoSuchPath)` alone creates, the `[pathwrite] ... may be cut` line | sites.txt 3 |
| L1 | unaos/crates/kernel/src/fs/vfs.rs, unafs.rs | native_miss / splitread read_miss: `RootMissing` is absence | resolve_path's miss; carried code read a missing path on a native root as a read error |
| L1 | unaos/scripts/specs/x86-aether.spec | BUSYREAD row (`overwrite=ok`; `heldlock=` from L4) | the witness row without the save leg |
| L1, L3, L4 | docs/dev/blueprint/storage.md | BP-storage-3 / 11 / 13 CHANGED clauses, BP-storage-29 new | LAWS: an invariant changes in the commit that changes it |
| L3 2f5b6a4db | user-lumen, user-midden, user-aether, user-una (fs, editor), user-holocron, user-diag | refused-save lines | sites.txt 5..11 |
| L3, L5 0ee515dcc | handlers/matrix/src/trash.rs | Vault read_file / stat / get_attr: `RootMissing` is absence | `cargo test -p matrix` red without it |
| L3 | unaos/crates/kernel/src/video/prtscr.rs, wifi/firmware.rs | the two `FatError::NoMemory` match arms (from 73bedbfee, moved forward) | L3 takes the NoMemory variant; without the arms L3 does not compile |
| L4 9467f77f6 | unaos/scripts/specs/x86-test.spec | `FORBID :: ACCTBUSY: .* -> FAIL` | the ACCTBUSY spec row |
| 615db2712 | vfs.rs, wholefile_core lib.rs, x86-aether.spec | comments name "the SAFE-SAVE plan", not an untracked path | no dangling path |
| L3 2f5b6a4db | unaos/libs/sys/vein_ring3/src/files.rs | `append`'s PATH writes go through `path_write1`: an identical SYS_PATH_WRITE asked again on -EAGAIN (`retried`, RING3_BUSY_BUDGET) | added by the re-cut and missing from this table until READSIDEFIX (SR10249, F5e); judged safe and tested there (sites.txt 5) |
| L2/L3 | unaos/crates/user-midden/src/fsio.rs | `write_at` is `files::append` (so Midden's history writes take the retry above) | the same omission (F5e) |
