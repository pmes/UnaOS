# STREAM-FMP4 — the order of the work

Executor striaexport, branch `exec-rmbp-striaexport`, base e7074884f, ledger SR1403-SR1406.

1. **The measure and the design:** `design.md`, with `probe-cut.rs` (`logs/cut.txt`) and `probe-readidx.rs`
   (`logs/readidx.txt`). MEASURE: PASS with these decisions:
   - A: progressive stays the default;
   - mfra on;
   - mehd absent: the fMP4 sink is append-only;
   - the host face later.

   Plus the addition DEMUX-TORN-MOOF as SR1405, and conditions a-d.
2. **The pins first** (caaa03bb7, SR1403 step 1): the one-shot's 12 fragmented digests, measured on e7074884f
   (`logs/pins-measure.txt`, `logs/pins-green-e7074884f.txt`).
3. **The one emitter** (581d488b7, SR1403 step 2): `build/frag.rs`, with `mp4_fragmented` moved onto it. The pins are
   green unedited; go-red: one trun byte.
4. **The streamed writer** (23bc3d69f, SR1404): `build/fmp4.rs`, `MuxStream::Fmp4`, and its tests (`logs/sr1404-*`).
5. **The reader at a tear** (632a34cf1, SR1405): `tests/torn_moof.rs`, red first on 23bc3d69f
   (`logs/sr1405-before-23bc3d69f.txt`), then green (`logs/sr1405-*`).
6. **export_core's choice and the stop rule's row** (SR1406, `logs/sr1406-*`), `reader.md`, and the ONE final run
   (`logs/final-suites.txt`).
