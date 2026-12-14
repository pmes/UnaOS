# STRIARENDER — R3: what the render engine needs from audio_core::mix

NOTHING. The engine (`timeline_core::render`, sound road `render/sound.rs`) mixes its tracks itself into ONE PCM16 stream
at the project rate, with audio_core as it stands at 672feab4d:
- `ramp::at(e0, e1, j, n) -> i64`
- `ramp::gain_q16(cdb) -> i64`
- `resample::Sinc::{new(from, to, ch), at(&[f32], first, out_first, n) -> Vec<f32>, delay(), rates()}`
- `resample::linear_pos`
- `stretch::Wsola::{new(rate, ch), set_rate, push, pull}`

Each face writes that one stream to one output: on UnaOS one `SYS_AUDIO_OPEN/WRITE` stream (ONE mixer source per program),
and in an export the encoder. The EDL therefore needs no per-track mixer sources, no `set_gain_ramp`, no `align` and no
offline `Mix`.

Consequence for the kernel mixer: its `videoplayer` parts serve only the kernel EDL mode and retire with it. They are
`set_gain_ramp`, `gain_at`'s ramp queue, `align`, the `tap`, and `video::export::bus`'s offline capture. `audio_core::mix`
needs only what every program source already uses: open at a rate, write, end, state, and the per-period saturating sum
and master. Stria asks for no new signature.
