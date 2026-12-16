# DEMUX-READ-SPANS — the memory-only accessors and who still calls them (the seat's condition 6; at SR1427)

`Demuxer::sample_data()`, `bytes()`, `first_sample()` and `into_data()` borrow a memory open's file; on an `_at` open they
answer EMPTY (each documented so). `Demuxer::in_memory()` says which kind a caller holds. Every call left in audio_core,
gneiss_pal and stria (grep over their `src/`, `logs/` beside this file), and why it is safe:

| site | call | safe because |
|---|---|---|
| `unaos/libs/media/audio_core/src/container.rs` (MkvTrack::new) | `d.sample_data(s)` | inside `if d.in_memory()`; the source branch reads through `read_sample` |
| `unaos/libs/media/audio_core/src/container.rs` (MkvTrack::packet) | `self.d.sample_data(&s)` | the expression is `if self.d.in_memory() { .. } else { &self.buf }` |
| `unaos/libs/media/audio_core/src/container.rs` (Bytes::of) | `d.bytes()` | `if d.in_memory() { Bytes::Mem(d.bytes()) } else { Bytes::At(d) }` |
| `libs/gneiss_pal/src/dsp/video.rs` (a `#[cfg(test)]` unit test) | `d.packet_at(..)` | the demuxer is a `Demuxer::open(Vec)` of the test's own bytes |
| `handlers/stria/src/decode_swap.rs` (SetIndex::scan) | `demux.sample_data(s)`, `demux.packet_at(s)` | the arms after `if !demux.in_memory() { try_packet_at .. }` |
| `handlers/stria/src/media.rs` / `media_bus.rs` (the Player) | `Demuxer::open(bytes)` | a memory open of the whole file: owed DEMUX-READ-SPANS-PLAYER |

Held by `handlers/stria/tests/spans_host.rs` `the_host_readers_of_a_source_reel_use_the_fallible_forms` (nle.rs: no
`cursor.next_packet()`, no `demux.bytes()`, no `first_sample(`; decode_swap.rs: no `.bytes()`, every `sample_data(` on a
line with `in_memory()`; the face hands reels by path).
