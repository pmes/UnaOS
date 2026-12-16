# DEMUX-READ-TABLE: the progressive table, measured before and after (tests/spans_table.rs at SR1477, logs/sr1477-*)

The film is GENERATED: `build::Mp4Stream` writes it over a sink that keeps only the head and the moov; the source serves
the payload as a function of the offset. 2 hours, 180,000 avc1 frames at 25 fps (an IDR every 25) and 337,500 AAC units:
517,500 samples, one per chunk (the stream writer's shape). Each call at most 32 KiB.

| 2-hour progressive | open: calls / bytes read | held after open | peak during open | seek + its first packet |
|---|---|---|---|---|
| whole table (today's default), no B pictures | 130 / 4,203,101 B | 28,981,310 B | 57,961,406 B | 0 calls + the payload |
| **paged**, no B pictures | **12 / 200,832 B** | **108,710 B** | 254,350 B | **3 calls** (chunk page, size page, payload) |
| whole table, B pictures (a ctts entry per frame) | 174 / 5,643,117 B | 28,981,310 B | 57,961,406 B | 0 + the payload |
| **paged**, B pictures | **57 / 1,641,344 B** (45 of them: the ctts read once) | **111,526 B** | 322,958 B | **4 calls** (+ the ctts page) |

- Held drops about 266x (28,981,310 B to 108,710 B); the open reads 1/21 of the bytes (no B pictures).
- `share()` of a paged open allocates its cursor only (test `a_share_copies_no_table`: under 2 KiB; the go-red that
  deep-copies the tables holds 55,284 B).
- The whole stream played paged equals the whole table's by a rolling hash over every packet's fields and bytes
  (517,500 packets), with and without B pictures; playing holds no more than 512 KiB above the open.

## C10: the page cache (pages of 32 KiB kept per list per track), the B-picture film

| cache | seek-then-play (20 seeks, 75 packets each) | reverse scrub (200 one-step seeks from the end, the keyframe each) |
|---|---|---|
| 0 | 3,564 calls / 116,785,152 B | 800 calls / 26,189,312 B |
| **1 (default)** | **140 / 4,587,520 B** | **288 / 9,433,600 B** |
| 2 | 140 / 4,587,520 B | 286 / 9,368,064 B |
| 4 | 140 / 4,587,520 B | 281 / 9,204,224 B |

- 0 re-reads a page for every sample (25x the calls). 1 is within 3 % of 4 and holds a quarter of its pages, so
  `table_at::PAGE_CACHE` = 1; `OpenOptions::page_cache` sets it. The test pins the default within 5 % of the fewest.
