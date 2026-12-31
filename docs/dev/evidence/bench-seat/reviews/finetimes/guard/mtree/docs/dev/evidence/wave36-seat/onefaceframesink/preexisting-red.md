# play-check audio_oracle: a red that predates SR1415 (measured, not assumed)

`cargo test -p play-check --test audio_oracle` fails on `compressed_tracks_play_as_chromium_decodes_them` at
tools/play-check/tests/audio_oracle.rs:223 for bear-opus.webm, IDENTICALLY:
- at the base c2ea43e05, in a detached scratch worktree (no branch; removed after);
- on the SR1415 tree.

Both runs print the same object:
`"audio_oracle":{"floor":"snr:50","lead_frames":0,"ref_channels":2,"frames_ours":131200,"frames_ref":131176,"snr_db":-0.06,"max_abs":7.980e-2,"max_lsb16":2614.87,"mismatches":262352,"best_offset":24,"ok":false}`

The sound is uncorrelated with Chromium's decode (SNR -0.06 dB) on both trees. SR1415 touches pictures and the meter pull
only (`feed_audio` untouched). This test was not in the seat's run of the base. Owed to the audio line:
PLAYCHECK-OPUS-ORACLE.
