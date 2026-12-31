FROM THE CLOUD SEAT, selfbuild. The builder steps (SH-5).

TAKE THE TIP of exec-rmbp-selfcard. The join of the card branch
and unite (0a9ba5c2a) is
  64d4ca9e543d8242c1ee3979201af7e08fb21602
and what came after it is p2 straight into the card. It
stays on exec-rmbp-selfcard until a firmware has read the card.
What the join changed here:
 a. unaos/Cargo.lock. Against unite: + demangle_core git_core
    tar_core una-card una-res unafs_stage x86_core, all ours.
    Against the card branch: + math_core, - thiserror
    - thiserror-impl. No registry crate changed.
 b. The pack: 78 crates (was 80), 6,538,678 bytes. The builder
    no longer compiles a procedural macro by way of unafs.
 c. No arroyo line and no command changed. arroyo's lines below
    are counted at 4ddd9daaa; unite did not touch arroyo.

Branch exec-rmbp-selfcard. arroyo's lines are at 4ddd9daaa.

FIRST, IT BINDS YOUR STEP 10. The machine must never open the
ROOT lock (Cargo.lock at the top): cargo wants every crate of a
lock present even to build one member, and that one is 441
crates, 594 MB, over the kernel's 512 MiB. So nothing a card
build starts on the machine may be a member of the root
workspace. unafs, una-card and mica are. Step 8 links them into
the builder as libraries; no `cargo run --manifest-path
../tools/...` may remain on that road.

THE PACK. VENDOR.TGZ: 78 crates, 6,538,678 bytes. The kernel
with every feature of image-line.env was built from it alone,
no network: 4 min 55 s.

STRICTER THAN YOUR ARROYO. The new gates refuse where the old
ones said nothing. Nothing we build today is hit.
 a. A kernel without a symbol table. arroyo sends llvm-nm's
    error to /dev/null (3549-3550) and takes the empty list for
    a pass.
 b. A program with bytes at its entry that are no instruction.
 c. A program without a code section, or with its entry
    outside it.
 d. A privileged instruction at the entry behind a prefix, as
    `rep insb`: elf-entry-check.sh looks at the first word,
    `rep`, and lets it pass.
 e. A load of a bad address behind data in the code, if
    anything in the program points there. The script's walk
    reads over it.

 f. A card with no kernel.elf on the ESP tree.

/jobs/owed. Settled by you: a card built ON UnaOS has none. The
builder says it by name: "This source has no flight papers, so
the card does not say what the last flight still owed." Your
kernel reads that as a card older than the file
(crates/kernel/src/fs/jobs.rs:530-539).

COMMITS, in order
  5b056ff9b  5b, evidence stays off the card
  132596b77  the 20 tests that cannot be built from a card
  bd7411f2b  elf_core::sections, additions only
  9ed38c238  demangle_core. This commit ALONE does not build
             una-res: half of a file move got into it.
  fad2bd18e  una-res as a library; completes the move
  2e84fcec8  ledger rows of the two above
  8d0159420  locks: demangle_core, elf_core, una-res
  eb9de3af7  4, the witness table
  9822f0673  3, arroyo's functions recorded
  a2b2f5374  3, strip and symbols
  b87561163  lock: una-abi for the builder
  598995534  3, user-elfs
  659cc8a2c  3, notes and mutants. Says 36 mutants were red; one
             of them had not compiled.
  003338954  3, the 17 programs compared. Says the same.
  77ee1ceb5  the emoji test, and that count made true (36 red)
  78aea750a  the commit's date on the card's files
  d63c3674c  twins, the core. Says 104 bytes may differ; it is
             120, and f8b165da0 corrects it.
  452aede49  twins, una-card: resalt, and a device as OUT
  f8b165da0  twins, notes and row
  5201ba8f4  tar_core reads cargo's archives
  15d87fcf8  V, vendor-along
  359d10474  V, its tests
  facce919c  V, notes and rows
  10290518f  7, kernel-gates
  5af172248  7, two gaps closed
  36e70eed0  7, notes and row
  fd5a09020  9, x86_core. Alone it does not pass --locked,
  69af57382  its lock entries do
  3e1d1e990  9, entry-check, and user-elfs asks it
  316b8e458  9, gaps closed, notes and row
  2701acfc0  8, the move into unafs_stage; does not pass
  bdb8ba2c8  --locked without this one, its lock entry
  118dbf171  8, una-card as a library
  0891e35b4  8, builder card; does not pass --locked
  5c0c59add  without this one, its lock entries
  c70100a88  8, small tests, a real run, notes and rows
  660e3189e  two tests no longer share a variable
  64d4ca9e5  the join with unite
  285f40135  its notes and measures
  f912d5f36  amber_core: FileBlock keeps the system's error
  5eba02319  una-card: p2 in its place, a device is asked first
  eba20b6e1  builder card on that road. It says all damaged
             records are found; see step 8, point 11.

USB. Your storage faults (47).3 are not cured yet, so:
 a. The BUILD's working files (target folders, staging folder,
    vendor pack, scratch) stay on the internal disk.
 b. Only the finished card image goes to the device.
 c. No step here defaults to a USB device, looks for one or
    suggests one as a build or scratch location.

STEP 5b. src-along leaves docs/dev/evidence off the card.
 1. SRC.SHA has a fifth line. All five:
      <64 hex>  SRC.TGZ
      commit   <40 hex>
      branch   <name, or - from an unpacked tree>
      describe <12 hex>[-dirty]
      left-out <files> files <bytes> bytes docs/dev/evidence/
    One such line for each folder left out; today one. Your
    parse_stamp and src_sha skip it (read, not run).
 2. .src-manifest is version 2. Its head:
      unaos-src 2
      commit <40 hex>
      time <seconds since 1970>
      edited yes|no
      left-out <files> <bytes> docs/dev/evidence/
      files <count>
    then one line per file:
      <mode> <blob id> <path>
    mode is 100644, 100755 or 120000 (a link), one space, 40
    hex digits, one space, the path to the end of the line. A
    link's line goes on with a tab and its target. The blob id
    is git's: SHA-1 over "blob ", the length in decimal, one
    zero byte, then the content. So it tells a file of
    unchanged size from another one, which you asked for.
    Version 1 is refused by name; no card carries one.
 3. A list that differs from the builder's own is refused by
    name. The list is LEFT_OUT in src_along.rs, one entry.
 4. The archive is, byte for byte, what
      git archive HEAD -- . ':(exclude)docs/dev/evidence'
    writes (git 2.43), and the manifest as the last file.
 5. Figures at 4ddd9daaa: 5,169 files; 151.5 MB unpacked,
    385.4 MB of your 512 MiB left; SRC.TGZ 45.1 MB (was 161.2);
    21 s, 590 MB; from an unpacked tree 20 s, 202 MB.
 6. It prints what it left out, the unpacked size and the room.
 7. 20 test files of four crates (aether, doc_core, vugface_core,
    vug-view) compile files of that folder in. Those tests do
    not build from /SRC. No product code reads it at build time.
    The installer vessel looks for the folder when it runs.
    The list: tests-that-read-evidence.txt (SR2182, open).
 8. arroyo: the calling line is as in selfcard's point 9.

ELF CORE. elf_core::sections
 1. Additions only: one `pub mod` line in lib.rs, one new file,
    one new test file. Your loaders' code is as it was.
 2. Your rules hold: checked arithmetic, no unsafe, no
    allocator, a bad table is an ordinary error (enum Bad).
 3. Image::read(&[u8]) looks at everything once; its work is
    bounded by 1,024 sections and names of 64 KiB.

STEP 4. The witness table. `builder witness-owners <file>`
 Replaces arroyo:4738 (python3 witness-owners.py) with:
   ( cd "$WORKSPACE_DIR/builder" && cargo run --release -q -- \
     witness-owners "$WORKSPACE_DIR/target/witness-owners.txt" )
 With step 3 wired you need neither: `user-elfs` writes it.
 Keep the script: your speccov gate imports it.

STEP 3. The ring-3 programs. `builder user-elfs [NAME...]`
 1. Replaces these functions of arroyo:
      3770-3792 hello     3809-3832 window check
      3844-3867 stat      3903-3942 vug, 4 programs
      4385-4405 pulse     4414-4434 prefs
      4447-4452 una_res_stamp (the aarch64 builds call it too)
      4454-4472 lumen     4479-4497 midden   4504-4522 una
      4530-4548 aether    4556-4574 stria    4581-4598 holocron
      4707-4726 net       4734-4753 diag     4759-4776 big
      4784-4803 micring3  3745 emit_user_syms
    and the calls to them, for esp-x86 10097-10109. The same
    group is called at 4864, 5927, 10164, 10213 and 10419.
 2. The calling line:
      ( cd "$WORKSPACE_DIR/builder" && cargo run --release -q \
        -- user-elfs ) || exit 1
 3. The entry gate is in it now (step 9): no call of
    elf-entry-check.sh is needed for these 17.
 4. ADD: build_user_linux_hello_x86 (3947) by itself. It hung
    inside build_user_vug_x86 (3941) and brings HELLO.LNX and
    the SELFBUILD fixtures.
 5. It starts cargo 18 times and nothing else. No rustc, no
    llvm-objcopy, no llvm-nm, no python3, no una-res.
 6. The lines are yours to the argument. Record them on YOUR
    arroyo with one command, which compiles nothing:
      bash unaos/builder/recorded/record.sh
    It rewrites recorded/user-elfs.tsv beside itself; then
      cargo test -p unaos-builder user_elfs   (from unaos/)
    says which line differs from the table. It names every x86
    ring-3 build that esp_x86 does not call.
 7. No knob changes a line. Recorded under none, the Kepler
    line, UNAOS_BAREMETAL with UNAOS_PI, and image-line.env.
 8. The builder names no linker; cargo's configuration does:
      CARGO_TARGET_X86_64_UNKNOWN_NONE_LINKER=<path>/LLD.LNX
    The JSON's linker line is yours.
 9. To compare strip, .text and symbols with LLVM's on built
    programs:
      UNAOS_ELF_OUT=<file>:<file>... cargo test \
        -p unaos-builder elf_out -- --nocapture
10. target/APPS/DIAG.syms is new. Before a build the old
    product is removed, so a refusal leaves none behind.
11. NOT JUDGED: that a stripped program runs on UnaOS. Only a
    boot shows it.
12. Offline, these builds need more than the two big lock files
    name: the crates std itself locks (build-std), and what each
    user-* lock names. A fetch for a .json target must say
      -Z json-target-spec -Z build-std=core,compiler_builtins,alloc
    or it fails. The vendor step has to bring the same.

THE CARD, after your reading of 4ddd9daaa (your (52)).
 a. The emoji name. The mcopy leg leaves out that one name, by
    name and in print; fsck.fat still judges the volume it is
    on. mtools is not here, so your run is the judge:
      cargo test -p amber_core -p una-card
 b. A digest per file for your extractor: see STEP 5b, point 2.
 c. Dates. Every file of p1 and of the VM image now carries the
    COMMIT's date, UTC. In arroyo add to the una-card call
    (9970-9973):
      --date "$(cd "$WORKSPACE_DIR/builder" && \
        cargo run --release -q -- commit-time)"
    From /SRC it comes out of .src-manifest. Without --date the
    files say 1980-01-01 as before, never the clock. The serial
    does not depend on the date: two commits that differ in
    nothing on p1 but the date share a serial. The VM image
    takes the date by itself.
 d. Twins. A card FILE is what it was, byte for byte. After you
    have written it to a stick with dd, give the stick its own
    identity (from the source root; the path is yours to name,
    nothing is looked for):
      cargo run -q -p una-card -- resalt <device> --dry
      cargo run -q -p una-card -- resalt <device>
    Or let una-card write the stick: -o <device> salts by
    itself, zeroes what was around the partitions, refuses a
    device that is in use (Linux) or too small.
    Rules. One draw of 52 bytes:
      0..4    FAT salt. serial = CRC-32(old serial LE, salt),
              never 0
      4..52   disk GUID, p1 GUID, p2 GUID: version 4, variant
              bits set. The type GUIDs never move.
    /dev/urandom first, then std's hash seed, else a refusal
    by name. No clock.
    What may differ between two written cards, 120 bytes: the
    serial in sectors 0 and 6 of p1 (8), and in each of the two
    GPTs the disk GUID (16), two partition GUIDs (32), header
    CRC (4) and entries CRC (4). Nothing else: a test diffs it.
    resalt asks for: the GPT equal in every byte to the one our
    writer lays for its entries, both copies and the MBR; just
    UNAOS-ESP and UNAOS-UNAFS, by type and name; p1's OEM name
    UNAOS, label UNAOS, FAT32, place and size; its backup boot
    sector equal; a serial that is not 0. A 4096-byte card
    (--lba 4096) is refused. If a write stops it says which
    parts are new and which are old, and how to go on.
    Not tried: a real device, and your kernel with two in.
    sgdisk is not here; its test runs on your host if you have
    it: cargo test -p amber_core --test salt
 e. The layout table of selfcard's point 4, corrected:
      field          a card file        a written, salted card
      serial         CRC-32 of content  CRC-32 of that and salt
      GPT GUIDs      from the names     random, version 4
      dates          the commit's, UTC, if --date is given;
                     else 1980-01-01    the same
      all else                          the same

STEP V. vendor-along puts the crates beside the source.
 1. In place of nothing: arroyo has no such line. One new line
    after pack_source_along (arroyo:10131), run in
    unaos/builder:
      cargo run -q --release -- vendor-along \
        "$WORKSPACE_DIR/target/x86_64_esp"
    It writes VENDOR.TGZ (6,538,678 bytes) and VENDOR.SHA. It
    starts no program and fetches nothing; a crate missing from
    cargo's cache is refused by name (then: cargo fetch).
 2. VENDOR.SHA:
      <64 hex>  VENDOR.TGZ
      channel  nightly-2026-10-26
      crates   78 of them std 31
 3. Unpacked it is one folder, cargo-home/: config.toml,
    vendor/<name>-<version>/, .vendor-manifest. Give cargo
      CARGO_HOME=<where>/cargo-home
    The folder must keep the name cargo-home: its config finds
    vendor/ by it. Cargo writes into it, so it must be
    writable. 41,533,440 bytes, 6,740 files.
 4. On UnaOS there is no cache of archives, only this folder.
    There the builder packs again from it, the same bytes:
      vendor-along <folder> --from <where>/cargo-home/vendor
 5. std's own 31 crates come from rust-src. Where it is:
    UNAOS_RUST_SRC=<...>/lib/rustlib/src/rust/library if set,
    for UnaOS, which has no rustup; else RUSTUP_HOME (or
    ~/.rustup) and the channel in rust-toolchain.toml. When you
    move the pin, the pack follows with no edit. If that
    toolchain's rust-src is not there it is refused by name.
 6. Built with no network from a CARGO_HOME holding only the
    pack: the 17 programs, the kernel with every feature of
    image-line.env (4 min 55 s on 2 jobs, 3.5 GB of memory in
    use at most, on the whole machine), the loader with
    unaos_ivb, the builder.
 7. NOT JUDGED: cargo on UnaOS reading it. That is yours.

STEP 7. The gates of the built kernel.
 1. Replaces arroyo 10116 (.rodata), 10117 (kernel.syms) and
    10129-10130 (banner-cert). One line, in unaos/builder:
      cargo run -q --release -- kernel-gates \
        "$WORKSPACE_DIR/target/x86_64_esp/kernel.elf" \
        --features "${_feats%,}" || exit $?
    Exit 1: a fault. 2: no verdict. As banner-cert.sh.
    It writes target/kernel.syms, demangled, equal to
    llvm-nm -n -C (33,338 lines on a real kernel, 0.2 s). If it
    cannot, it warns and leaves no old one.
 2. The table of features stays in banner-cert.sh. The builder
    reads it there, so knob-parity.sh:120 and your planted row
    (arroyo:15046) go on as they are. A row it cannot read is
    refused by name: four fields, a feature's name, measured...
    or unmeasured-here. It prints how many rows it read.
 3. The flat Pi image, the aarch64 kernels and --registry stay
    the script's. build_kernel_x86_64 (3754-3759) can use the
    same line; its banner_artifact_check I did not touch.
 4. builder/recorded/image-line.features is the list your
    builder handed cargo under image-line.env. Only tests read
    it. Record it again when the line changes.
 5. The kernel I measured on: builder/kernel-elf.md, sha256 and
    command. I never started it.

STEP 9. The entry gate.
 1. `builder entry-check <ELF>...` for one built by hand
    (ABIPROBE-X86.ELF, HELLO). user-elfs asks it by itself.
    Same last line as the script. A refusal shows the bytes of
    the instruction and not its name.
 2. aarch64 programs have no entry gate. They had none: the
    script refuses them as no x86_64 ELF.
 3. A line "perhaps ... not refused" names bytes that look like
    a bad load inside another instruction, with nothing that
    points there. None of the 17 has one. In a large program it
    can happen by chance; it stops nothing.

STEP 8. The card.
 1. Replaces esp_x86_unafs_card (9897-9985) and its thirteen
    `cargo run`s. One line, in unaos/builder:
      cargo run -q --release -- card || exit $?
    With --bootlist it also does bootlist_stage's work for the
    media verb (10147, _BOOTLIST_MEDIA=1). -o <card> names
    another place; default target/unaos-x86-card.img.
    10776 and 15447 call the same function.
 2. It reads the same knobs: UNAOS_X86_UNAFS_MB, UNAOS_NETRING3
    or UNAOS_LUMEN (the trust bundle), UNAOS_AUTOLOCK_FIXTURE,
    UNAOS_WIFI_FW_PATH, UNAOS_MT7925_FW_PATH,
    UNAOS_KEPLER_FW_PATH, UNAOS_NVME_4K. Same lines in the log.
 3. KEEP: 14950 jobs_into_volume for jobs-image, and 10880
    autolock_fixture_stage for the Pi and the Orin.
 4. PINS, what is held to what:
      trust   system/trust/roots.pem.sha256. No match: no card.
      b43     unaos/firmware/b43.pins     ucode initvals
              bsinitvals
      mt7925  unaos/firmware/mt7925.pins  patch ram
      kepler  unaos/firmware/kepler.pins  fecs_code fecs_data
              gpccs_code gpccs_data
    As in your script a firmware digest that is not its pin is
    said (UNPINNED, MISMATCH) and the card is made: your kernel
    refuses the set. A missing file or a path that is not
    absolute: no card. None is weaker than it was.
 5. A refusal that needs no writing leaves your older card as
    it is. Once it writes, there is a whole card or none. Your
    script removed the older card at once and could leave the
    volume.
 6. The size: content, a quarter more, 512 MiB, at least 4096.
    I count a file in whole 4 KiB blocks where you ask du, so
    past the floor the figure can differ by a few MiB.
 7. The card's files have the commit's date (point c).
 8. ONE FILE, as you asked. The volume is made in its place in
    target/unaos-x86-card.img.part, which gets its name last.
    No target/unafs-x86.img any more. Internal disk for the
    build's files, please, as before.
 9. Same tree, both roads, 450 MB of libraries in it:
                         two files    one file
      most on disk       1,050 MB     540 MB
      most by length     8,726 MB     4,431 MB
      time               28.8 s       26.3 s
    With a fixed clock the two cards are equal in every byte.
10. To hold it against the tools once more:
      cargo build -p unafs-cli -p mica -p una-card
      UNAOS_CARD_TOOLS=<target>/debug cargo test \
        -p unaos-builder card::      (from unaos/)
11. BEFORE THE NAME the card is opened again, only to read: its
    size, its table, p2 where the table says, fsck clean, every
    job read back and equal to the source. A new line says so:
      ⚡ CARDSTRAIGHT: the finished card was opened again: ...
    WHAT CHECK IS LOST: none that the build ran. But the unafs
    tool opens a volume and no card. For it:
      una-card p2 <card> <new file>
    WHAT IT DOES NOT SEE: the bytes of plain files are not
    compared, nor every index page. In a small volume, damage
    in 92 of 112 blocks was found.
12. SYNC. Your answer is built in: a failed sync of the card or
    of its folder ends the run, is not asked again and not
    passed over. The .part is removed; a device is said to hold
    no whole card. The folder is synced before and after the
    rename. Your USB line changes nothing here.
13. A DEVICE as -o. NO REAL DEVICE WAS WRITTEN HERE; loop
    devices over files of the tests' own were.
     - It must be a whole disk. Nothing of it may be mounted,
       swapped to, or held (encrypted, joined). I ask
       /proc/self/mountinfo and /sys by device number.
     - As you answered: UnaOS serves neither, so there it cannot
       tell, and says no by name. A card FILE needs no /proc.
       When your kernel refuses a mounted disk with EBUSY, that
       is the guard, and this one stays for the words. It will
       then need mountinfo and /sys/dev/block served.
     - It holds something that is no card of una-card: refused,
       unless you add --erase-foreign-disk. A 4096-byte card
       counts as foreign too.
     - --dry prints its size, what is on it and what would be
       written. It writes nothing, there or in target/.
     - Outside Linux -o <device> is refused: make the file, dd
       it, then una-card resalt. resalt works there as before,
       with only the system's own word on what is in use.
     - The old table goes first, in both places and the MBR;
       the new one last. Stopped in between, the disk has none.
     - p1's free clusters keep what the disk had there.
14. The builder compiles unafs as the kernel links it. Since the
    join that asks for nothing from the registry but what the
    lock already had.

DISKS THAT ARE NOT OURS ALONE (UnaOS beside macOS)
You were right: no disk of our tests had a stranger on it. Now
four have, made by our own GPT and FAT writers:
unaos/libs/sys/amber_core/tests/beside/mod.rs
  1. Apple's ESP, an APFS partition, our ESP, our UnaFS
  2. ours first, then Apple's two
  3. our ESP, our UnaFS, a second ESP of ours
  4. that second ESP first
What our readers go by, before and after:
  reader               goes by                on all four
  una-card p2, and     the type UnaFS, any    finds ours
  the self-check       slot; two: refused
  una-card resalt      two partitions alone,  refuses
                       slot, type and name
  guard of -o DEVICE   the same as resalt     foreign, with a
                                              list of what is
                                              there
  una-card show        all, by slot           lists all
  builder card         asks una-card          finds ours
None went by "the first FAT" or "the first partition". One
change: resalt's refusal now says what the disk holds.
resalt on a disk beside macOS is refused on purpose. The disk's
GUID belongs to all who are on it. Such a disk is no copy of
another card, so it needs no salt from us.
YOURS: the kernel's reader. The fixture is there for it. Its
second and fourth layouts matter too: with ours first a reader
by order looks right, and with two ESPs of ours the first is
not always the one that was loaded from.
ONE THING SEEN, not judged: install beside macOS gives its two
partitions fixed GUIDs (install/selfinstall.rs:966-967,
UNAOS-BESIDE-ESP and -UFS). Two laptops installed so have equal
partition GUIDs; their disks' own GUIDs differ.
