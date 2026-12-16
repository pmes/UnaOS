# DEMUX-READ-SPANS — what the ring-3 Stria app supplies (one page, for the bench seat)

demux_core (SR1423-SR1425) and audio_core's container door (SR1426) read a file through a source the face supplies.
Ring 3 supplies **only `len()` and `read_at(offset, buf)`**; nothing else changes in the cores.

## 1. The source: `PathAt` (user-stria; `sys.rs:73-97` already wraps both calls)

```rust
struct PathAt { path: String, len: u64 }               // len from SYS_STAT at open, FIXED for the open
impl demux_core::ReadAt for PathAt {                    // Send + Sync: a path and a number
    fn len(&self) -> u64 { self.len }
    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        // ONE SYS_PATH_READ (59) at `off`, at most PATH_IO_MAX = 32 KiB; return its count (a short read is fine)
    }
}
```

- **Return values.** `Ok(n)` with 1 <= n <= `buf.len()`. `Ok(0)` only at or past `len`, or for an empty `buf`. The core
  never asks past `len`, and it refuses an `Ok(0)` inside the length (and an answer above the ask) as `Gone`.
- **Errors.** `-EAGAIN` / `-EBUSY` are `ReadFault::Busy(words)`: the same call may succeed later, and nothing was kept.
  Every other `-errno` is `ReadFault::Gone(words)`. Put the errno in the words (`"SYS_PATH_READ -5"`): the core carries
  them into `Error::Read`, and the app prints them on its refusal line.
- **A file that changes under an open reel.** Compare `SYS_STAT`'s size with `len` before a read and answer `Gone` on a
  difference. That is the host's rule (`handlers/stria/src/file_at.rs`), and it keeps stale bytes from ever being shown
  as a frame.

## 2. The opens (replacing `Demuxer::open(bytes)` at `main.rs:315`)

```rust
let src: Arc<dyn ReadAt> = Arc::new(PathAt::open(path)?);
let opts = OpenOptions { head_max: 8 << 20 };           // the app's window: the largest header element read whole
let d = if wav::is_wav_at(&*src)? { Demuxer::open_wav_at(src, opts) } else { Demuxer::open_indexed_at(src, opts) }?;
```

- **`head_max`.** It caps one moov / moof / sidx / mfra / Cues / Tracks read whole. A larger element is refused as
  `Error::TooBig { what, asked, cap }`. A 2-hour film's moov is 6.2 MB, and its mfra or Cues stay under 0.4 MB.
- **Playback.** Read with `try_next_packet()`. `Err(Read(Busy))` leaves the cursor where it was: ask again next tick.
  `Err(Read(Gone))` stops the reel by name.
- **Sound.** `audio_core::container::open_demuxed(d.share())` is unchanged: it reads its units through the same source.
  A fault is `audio_core::Error::Io`, and the same `block()` asked again continues sample-exact.
- **Memory-only accessors.** `sample_data()`, `bytes()`, `first_sample()` and `into_data()` answer EMPTY on an `_at`
  open. Use `read_sample()` / `try_packet_at()`; `in_memory()` tells you which kind you hold.

## 3. The lazy index rule (an `_at` index open)

- **At open.** The core reads the headers, the index (MP4 `sidx` / `mfra`, Matroska Cues), and the moofs or Clusters at
  the FIRST and LAST index positions. That is 12 calls for a 2-hour fragmented film at any bitrate; it never reads one
  header per fragment.
- **At a span's load.** Every other position is checked when its span loads (`load_at`, or the next span at the window's
  end). A position that holds no moof / Cluster refuses that load by name (`the index names a position that holds no
  moof`), and `index_trusted()` turns false. The app's recourse is to reopen with `open_at` (whole). That walks every
  top-level box: about one call per fragment, and for a cue-less WebM about 25 calls per second of film at 8 Mb/s.

## 4. Calls to expect (measured: tests/spans_heap.rs, costs.md; each call at most 32 KiB)

| operation | 1 Mb/s | 8 Mb/s | 32 Mb/s |
|---|---|---|---|
| open a 2-hour fragmented MP4 + mfra (`open_indexed_at`) | 12 calls | 12 | 12 |
| seek (`load_at`) | 3 | 3 | 3 |
| one second of playback (`try_next_packet`, both tracks) | 5 | 54 | 138 |
| reader's heap after open (index 7,200 points) | 313 KB | 313 KB | 313 KB |

- **Memory.** Each cursor (the picture's, and the sound's `share()`) keeps one 32 KiB read-ahead per track, plus the
  packet in hand. The largest packet is the largest sample: a 144 KB frame at 32 Mb/s, read straight into its packet in
  5 calls.
- **Progressive MP4.** The open reads the moov in 32 KiB calls (about 190 for a 2-hour film) and holds its 56 B per
  sample table. That table is DEMUX-READ-TABLE's.

## 5. Owed on the bench side

- **user-stria.** The opens above, `PathAt`, and the refusal line carrying the fault's words. FILE_CAP no longer bounds
  the film, only `head_max` and the table.
- **The kernel's vplay / player `read_all`** (DEMUX-READ-SPANS-KERNEL): the same opens over a kernel-side source.
