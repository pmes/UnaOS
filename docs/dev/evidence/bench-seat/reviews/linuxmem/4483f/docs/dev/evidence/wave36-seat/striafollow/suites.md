# The arc's suites, once, at 0010ded8a (SR1546-SR1550's last code commit)

| crate | binaries | passed | failed | ignored | rc |
|---|---|---|---|---|---|
| demux_core | 24 | 148 | 0 | 1 | 0 |
| timeline_core | 17 | 1907 | 0 | 1 | 0 |
| stria | 28 | 1894 | 1 | 12 | 101 |
| thumb_core | 7 | 25 | 0 | 1 | 0 |
| audio_core | 19 | 113 | 0 | 2 | 0 |
| gneiss_pal | 6 | 115 | 0 | 0 | 0 |
| nle | 5 | 66 | 0 | 0 | 0 |
| matrix | 10 | 75 | 0 | 0 | 0 |
| play-check | 3 | 10 | 1 | 0 | 101 |

export_core and aether: `--no-run` rc=0 (logs/suites/*-norun.txt).

The two reds are the brief's known ones, not this arc's: stria `striaentryusage_bare_word_refused_with_usage` (container font) and play-check `compressed_tracks_play_as_chromium_decodes_them` (bear-opus.webm). stria's per-binary counts equal those of each split commit's run (cmp.py: no differences).
