# DEMUX-STREAM-TABLE — the order of the work (MEASURE condition 1)

Executor striaexport, branch `exec-rmbp-striaexport`, base c14639468. Ledger SR1396-SR1398.

1. **The measure, before the design.** A probe (`probe-main.rs`, its own binary with a counting allocator, `--release`)
   ran on demux_core at c14639468; its output is `probe-before.txt`. The design (`design.md`) was sent to the coordinator
   and returned MEASURE: PASS with five conditions.
2. **The pins, before any change** (commit 36ab3ee34, SR1396 step 1 of 2). `tests/moov_bytes.rs` was written with zero
   pins and run on c14639468 (`logs/pins-measure.txt`); its digests became the pins, and the file was re-run green
   (`logs/pins-green-c14639468.txt`). Neither `src/build/moov.rs` nor `src/build/table.rs` existed. The striaexport
   `memory.md` MP4-index row was corrected in the same commit (condition 3).
3. **The one moov writer** (SR1396 step 2 of 2): `src/build/moov.rs` and `src/build/table.rs`. The same pins are green
   unedited (`logs/sr1396-binaries.txt`). Go-reds:
   - one stsc byte: 3 digests red (`logs/sr1396-gored-stsc-byte.txt`);
   - the offset escape removed: the table kat and the file past 4 GiB red (`logs/sr1396-gored-escape.txt`);
   - the entries kept through finish and the moov built in memory and copied (the c14639468 shape): the finish-peak test
     red at 26.6 B/sample (`logs/sr1396-gored-moov-in-vec.txt`). An earlier mutation, only the moov built in a `Vec`
     after the entries were freed, did NOT red: at SR1396 the finish peak is the table conversion, and the freed entries
     cover a moov. SR1397's finish-peak test, with nothing left to free, reds on that one (see its log);
   - no_std: `cargo build -p demux_core` green (`logs/sr1396-nostd.txt`); a planted `std` use refused
     (`logs/sr1396-nostd-gored.txt`).
