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
4. **The table pushed live** (SR1397): `Mp4Stream` keeps one `Table` per track (`Streamed { spec, table }`); a pushed
   sample's bytes go to the sink and only its table entry stays. The pins are green unedited and the held heap is exactly
   the closed form (`logs/sr1397-binaries.txt`). On the 2-hour shape: 4,248,544 B held, 4,314,656 B at finish
   (5,698,432 / 5,764,544 with B pictures); before, 47.2 / 59.8 / 69.1 MB. Go-reds:
   - `Blocks` replaced by one doubling `Vec`: the push peak 14,746,595 B over a final 12,649,440 at 1e6 samples, red
     (`logs/sr1397-gored-doubling.txt`);
   - the chunk offsets as u64: the closed form red (`logs/sr1397-gored-u64-offsets.txt`);
   - the moov built in a `Vec` at finish (the mutation that did not red at SR1396): finish adds 80,416 B at 997
     samples and the 2-hour finish peak is 15.65 MB, red; the 2-hour write pin red too
     (`logs/sr1397-gored-moov-in-vec.txt`);
   - no_std: `cargo build -p demux_core` green (`logs/sr1397-nostd.txt`).
5. **SR1398:** the fMP4 measure as its own file (`fmp4.md`; probe `probe-fmp4.rs`, output `logs/fmp4-probe.txt`), owed
   STREAM-FMP4, and the ONE final run of the suites at 72e3c5735 + this commit's documents (`logs/final-suites.txt`).
