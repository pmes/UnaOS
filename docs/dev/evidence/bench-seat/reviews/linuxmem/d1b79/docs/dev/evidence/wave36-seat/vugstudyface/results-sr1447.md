# SR1447 — the suites once (R143), and the arc's account

VUGSTUDYFACE, commit 5 of 5, at d7421a4ec (SR1446). No source has changed since.

The load wait (C8: the 1-minute and 5-minute load under 6, at least 6000 MB) was applied before each run.

| run | load at start | result |
|---|---|---|
| `cargo test -p geom_core -p volmesh_core -p fea_core -p doc_core -p vugface_core -p vug-view` (dev, once) | 1-min 4.50, 5-min 3.52, 15,105 MB | rc 0 in 1,773 s: 620 passed, 0 failed, 1 ignored (sr1447-full-suites.txt) |
| `cargo test --no-run -p doc_host -p scan -p photo` (the other dependents) | 1-min 4.49, 5-min 5.64 | rc 0 (sr1447-norun.txt) |

Per crate:

| crate | passed | ignored |
|---|---|---|
| geom_core | 63 | |
| volmesh_core | 58 | |
| fea_core | 98 | 1: peak_trust's Kirsch h 5 level, release only |
| doc_core | 158 | |
| vugface_core | 91 | |
| vug-view | 152 | |

The volume filled up around 21:10 (No space left on device). The coordinator removed stale caches belonging to other
seats; this seat removed only its own release cache. An attempt made inside that window died before compiling anything
and is not counted. The run above started at 21:10:31, after space had returned (14 GB free, 24 GB later).

The frames test ran inside the suite and rewrote five frames. Their words differ only in the measured solve seconds
(e.g. "SOLVED IN 23.73 S" against "20.50 S"); they are committed as this run left them.

## Owed

- The UnaOS face linking the core: user-vug does not link vugface_core today (0x2000 `.text` ceiling). That is its
  own arc.
- Folding the key vocabularies: vugface_core's modifier bits and `"\u{7f}"` against keyname_core. Named, untouched.
- A study cannot be set up on a body with no live solid (by design: "nothing to study").
