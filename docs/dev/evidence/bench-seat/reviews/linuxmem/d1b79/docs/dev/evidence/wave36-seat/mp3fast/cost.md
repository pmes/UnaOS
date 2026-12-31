# MP3-FAST (SR1441): costs, dev build, measured once

| what | before | after | log |
|---|---|---|---|
| a 2 h untagged MP3's length (115,092,000 bytes, 317,952,000 samples) | 437.18 s (a counting decode, SR1416) | **0.979 s** header walk, reading 115,092,000 bytes (the file, once) | MF-cost1 |
| the walk's table | - | 34,504 bytes (4,313 offsets) | MF-cost1 |
| a second `length()` | - | 0 bytes read (pinned) | mp3fast_walk_is_lazy_once_and_capped |
| the open (no walk) | - | 32,768 bytes read (pinned: under 256 KiB) | same |
| seek to 1 h + the first block (audio_core) | ~218 s (decode from the top, SR1416) | **0.0078 s** | MF-cost1 |
| the editor's door: open a 2 h untagged MP3 | 437.18 s | **1.10 s**, peak RSS 231,616 -> 234,332 kB | MF-cost2 |
| the editor: a run from 1 h in (one tick rendered) | ~218 s | **0.009 s** | MF-cost2 |

- **The walk is cheap**, so MP3 always walks rather than trusting its tag (C1). `length()` is exact; the tag is a cap.
- **The Player's first paint waits on the walk:** 0.98 s for 2 h dev, over 100 ms. Named PLAYER-LENGTH-OFF-THREAD (C4).
