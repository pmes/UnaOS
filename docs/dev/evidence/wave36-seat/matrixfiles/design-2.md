# matrixfiles: the designs of items 4, 5 and 6 (aa61f4e29; only a measurement written, tests/makers_cost.rs)

ALIGN
(a) CODEX: Matrix = Files; what a file shows small, and says of itself, is thumb_core's; the counted tree is Amber Bytes' model. R140, R144 "something pop up to give user context".
(b) BP-shape-2 / BP-handlers-4 / R104: what a card says of a film or a sound, and which folders keep their details, are no_std cores'. Outside: matrix thumbs.rs (the host's reads and threads).
(c) Kept: BP-shape-2, -10 (no dependency), BP-handlers-1, -2, -4. (d) LAWS 3, 5; R131. No decoder core, demux_core or audio_core changed.

## 4. MAKERS (SR1921): NO NEW NUMBER
Measured (load 7, by turns, middle of 5, seconds by the clock; processor the same by any number):
  makers                          1      2      3      4     most memory held at 4
  48 films of 1080p              4.8    4.1    4.3    3.5    82 MB
  48 films, one in five 4K       6.9    6.6    6.7    6.6    111 MB
  153 photos of 12 megapixels    4.4    3.1    3.2    3.3    30 MB
From 1 to 2 it is faster, from 2 on nothing is gained here and nothing lost; SR1608 saw 3 give 2.6 to 3.2 times one on a quieter day. So the rule stays: ONE LESS THAN THE CORES, at least 1, at most 4. Built: the
rule as a function of its own (`makers(cores)`) with a pin (1, 2 -> 1; 3 -> 2; 4 -> 3; 5 and more -> 4), so it is a decision and not an accident. Memory: the ONE gate, 320 MB said by all together; held at most 111 MB.
"One maker free of work ahead" is there since SR1831 and SR1839 (`next_job`; a single maker is told to make way) and pinned by thumb_more; a pin for 2, 3 and 4 makers is added if there is none.

## 5. THE CARD OF A FILM AND OF A SOUND (SR1922)
There today: length, a film's picture size. New, on the same lines, so that no card grows or moves (what has no room is left out, whole, the last first):
  "Length 3:21 \u{b7} H.264, AAC"                a film: its picture's and its sound's codec, by names people know
  "Length 3:21 \u{b7} MP3, 44.1 kHz, stereo"      a sound
  "Sound (MP3), \u{201c}Blue in Green\u{201d}"               its title, where the file says it; cut at its end to the room
thumb_core `about.rs` (new): `about(kind, src, caps, cancel) -> About { picture, sound: Option<codec>, rate, channels, title }`: a container by `Demuxer::open_at` / `open_indexed_at` as poster.rs opens it (its tracks), a bare sound by
`audio_core::facts::facts_of` over its first 256 KB and last 64 KB. Counted door, capped at 16 MB, the flag heard. Read only for a CARD, never for a row or a cell, by the looker, which has the file open: a card asked once.
  usage_core: `Previews::about(&Ask) -> Option<About>`, default None; `card::Open` takes it when it comes.
OWED BY NAME, for no core gives them without change: CARD-SOUND-TAGS (artist, album; audio_core reads the title alone), CARD-M4A-TITLE (demux_core reads no `ilst`; WAV and AIFF titles neither).

## 6. BYSIZE-NODES-EVEN (SR1923): BUILT. FILM-DARK-ONE-KEY: LEFT, its row says what is missing
The walk keeps 20,000 parts one by one and gives them to the folders it meets first. THE RULE INSTEAD: when they are used up, what is INSIDE THE SMALLEST finished folders goes under their "everything else", until half are free, and
the walk goes on; at the end the same bound holds for all: a folder is opened up only if it is larger than every one that was closed for want of room. So the largest folders are always drawn one by one, whatever their names. (What a folder
keeps of itself, its 64 largest and the rest, is as before.) model.rs, `Walker::thin`: over finished folders alone, by blocks, then depth, then path. Figures: every total, count, largest, span as before, by the
existing `Rest::add`. Each thinning frees half the limit, so its cost is spread over 10,000 entries. Trees within the limit: the same to the last field (thin never runs), pinned by the present tests.
Tests: 100 folders of 100 of 100 files (1,010,101): each top folder that has its own line is opened up; totals equal the plain sums; names turned round give the same tree; the time and memory of a million entries before and after.
Mending (mend.rs) knows such folders already (`Place::Under`).
FILM-DARK-ONE-KEY: measured in SR1860, the pictures between two keyframes cost up to half a film's each, for a decoder must decode every one of them. MISSING: a decoder that can say how light a picture is without making it (its DC
coefficients), or that skips what no other picture needs. That is the decoder cores', which this arc may not touch. A row, nothing built.

Order: 6, 4, 5, each its own commit.

## The seat's verdict: MEASURE: PASS for 4, 5 and 6, in the order 6, 4, 5; FILM-DARK-ONE-KEY left with its row
4: a pin for 1, 2, 4, 8 and 16 cores; the table with its spread; said plainly that this machine was too busy to show a gain past two. 5: a stated cap of bytes and time, never holding the screen; a title is text only, control signs out, cut with an
ellipsis at a stated length; pinned: a title of 1 MB, one with a line break. 6: within the limit the same to the last field; beyond it totals unchanged and the bound checked by a brute walk on random trees; what a person sees; Delete's
mend still equals a walk after the evening-out.
