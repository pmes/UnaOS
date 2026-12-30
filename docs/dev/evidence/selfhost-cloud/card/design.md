Designs of SRC.TGZ without git (step 5) and one FAT32 writer (step 6). From selfcard, at the tip after SR2136.

ALIGN
 (a) CODEX: Geode (archives) owns tar; Vaire (repos) owns the file list; Amber Bytes (disks) owns FAT32.
 (b) R104: cores, all no_std + alloc: NEW unaos/libs/fs/tar_core (tar writer and reader, gzip frame), git_core (as it is),
     amber_core (new module fat32_tree). Callers: builder and una-card, which are the programs that run on UnaOS too as Linux
     programs; the kernel's own TreeWriter (install/fat32.rs) and tar walker can move onto them later (the bench's).
     Outside the cores, std only: walking a host folder, reading files, command line.
 (c) BP-handlers-4, BP-shape-2, BP-storage's boot FAT rows kept; none changed.
 (d) LAWS section 3 (dependencies: built in UnaOS), section 5 (a test not run says so).

A. SRC.TGZ
 MEASURED: tree = 10,226 files, 128 executable, no symlink, no submodule, no .gitattributes, no tracked-but-ignored file,
   no name FAT refuses, no case clash, 5 paths over 100 bytes. git archive HEAD = 366,592,000 bytes; gzip -9 160.86 MB
   in 28 s; git_core::deflate level 9 160.90 MB in 33 s release. No tag, so `describe --always` is the short hash.
 1. LIST WITH A CHECKOUT: HEAD's tree through git_core (Repository::flatten_tree), not the index: SRC.TGZ is the commit
    SRC.SHA names, as today; a changed worktree is only stamped -dirty. Ignored and untracked files never enter. "A checkout"
    means a .git at the source root itself, not one found in a parent folder.
 2. LIST WITHOUT ONE: the archive carries one extra file, .src-manifest, last in the archive: commit, describe, commit
    time, then `mode blob-id path` per file. An unpacked tree has it. Pack again: files on the manifest, with the
    manifest's modes (FAT and the kernel's extractor keep none), bytes read from disk. Unchanged tree: same archive, byte for
    byte. Changed tree: changed bytes, plus new files that no .gitignore excludes (git_core::ignore; target/ is), minus
    deleted ones; describe then ends in -dirty, in SRC.SHA and in the new manifest, for good.
    No .git and no manifest: refused by name, nothing written.
 3. FORM: as git archive: pax global header with the commit, ustar, tree order with folder members, 0664/0775/0777,
    root:root 0, mtime = commit time, 10,240-byte blocking. Paths over 100 use ustar's prefix, longer ones a pax record.
    Submodule: refused by name (its source would be missing). gzip: mtime 0, no name, OS 255.
    So the archive is a function of the commit alone. The branch stands in SRC.SHA only (`-` without git).
 4. WRITER: no tar writer and no gzip writer exists (looked: kernel selfhost/tar.rs and extract.rs read; pixel_core
    gunzips; zip_core is ZIP). So tar_core is new, the shape of zip_core: deflate is git_core's, CRC-32 and gunzip pixel_core's.
 5. FACE: builder/src/src_along.rs, `builder src-along <dest>`; writes SRC.TGZ and SRC.SHA in today's shape. Runs nothing.
    arroyo keeps its own path until the bench wires it (one line).
 6. TESTS: (1) ours, less the manifest, equals `git archive` byte for byte (tar stream), on a fixture with exec, symlink,
    path > 100, > 255, empty file, and on this repository; (2) pack, unpack to a folder with no .git, pack: SRC.TGZ equal (red
    first: today's rule writes nothing there); (3) edit, add, delete, build output present: right files, -dirty stays through a
    second round; (4) refusals. System tar and gzip read ours where present.
 COST: whole archive in memory, about 530 MB while packing.
 FOUND: the kernel refuses an archive over 512 MiB unpacked (pixel_core inflate MAX_OUTPUT, set when the tree was 30 MB). We are
   at 350 MiB. For the bench note.

B. FAT32
 1. ONE WRITER: amber_core::fat32_tree, no_std, over amber_core's Block, on top of fat32_format (the layout Amber Bytes
    and the installer already use). It plans the whole volume from names and sizes first (too big or a bad name: refused, nothing
    written), then writes folders, files in 1 MiB pieces from a caller's reader, both FATs, FSInfo, boot sectors last. A
    std-only helper beside it (as file_block.rs) turns host folders into the tree. una-card and vm_image.rs both use it. una-card
    writes straight into p1, no temporary file. mkfs.vfat, mcopy leave una-card; the fatfs crate leaves the builder's product and
    stays as its test judge (an independent reader).
 2. LAYOUT against mkfs.vfat + mcopy:
    cluster size   the same table (to 260 MB 512 B, to 8 GB 4 KiB)          reserved 32, two FATs: the same
    FAT length     fatgen's formula, up to 1 % longer; data area not padded to a cluster boundary, mkfs.vfat pads it
    hidden         p1's first LBA (was 0)
    serial         CRC-32 of the content, never 0 (was the clock). Same card, same serial; another build, another. Not a constant:
                   the loader and the kernel tell volumes apart by it, and the installer's is "UNAS"
    FSInfo         exact free count and next free cluster, as before
    files          each in one run, folders first (was: order of mcopy)
    names          long name whenever the name is not plain upper-case 8.3; alias KERNEL.ELF for kernel.elf, else NAME~1
    times          1980-01-01 (was: now), as vm-image has today
    label          UNAOS, in the boot sector and the root folder: the same
 3. TESTS: a native judge in amber_core (reads a volume by the spec and refuses: FAT copies differ, cross-linked or lost
    clusters, wrong free count, bad dot entries, checksum or order of long names, chain length against size) and every file
    byte-equal. The three tests that are NOT RUN here run with it, and with fsck.fat, mkfs.vfat, mcopy where they exist. The
    builder's test reads the same volume through fatfs. Go-red: one mutant per check of the judge.

GRANT NEEDED: Cargo.toml (root: member tar_core) and both Cargo.lock files, path crates only: root + tar_core; unaos/ + tar_core,
git_core, amber_core to the builder. No registry crate enters. Without it neither step can link.
