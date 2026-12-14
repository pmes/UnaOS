# For the bench: `timeline_core::render::AudioRun::channels` (STRIA-CHANNEL-MAP, LEDGER SR1393)

`AudioRun` gains a REQUIRED method, `fn channels(&self) -> u16`. The ring-3 source on exec-striahome will stop
compiling until it adds it.

Return the channel count the run's decoder actually delivers in `read` (audio_core's `Decoder` / `Info` channels after
the open: an HE-AAC v2 reel the container calls mono returns 2), interleaved in the decoder's WAVE order. `read` hands
frames at THAT count, never converted to the project's.

`open_audio`'s `channels` argument is now only the project's count, a hint: the source must not refuse on it. The render
core maps every reel into the project's count:
- mono on both sides at unity;
- stereo folded (L + R) / 2;
- 5.1 by ITU-R BS.775;
- any other count refused by name (`Error::Format`).

Impls in the tree at SR1393:
- `handlers/stria/src/nle.rs` `HostAud`
- `unaos/libs/media/timeline_core/src/render/tests.rs` `ARun`
- `unaos/libs/media/export_core/tests/common/mod.rs` `ARun`

`Options` also gained `channels: Option<u16>` (`None` = the range's own rule): a struct literal needs `channels: None`.
