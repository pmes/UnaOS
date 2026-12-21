# FILEFACTS (SR1416): what a person gets for a bare MP3 (C7)

| where | before (6190d0a42; the go-red reproduces it, gored.txt) | after |
|---|---|---|
| `nle <verb> song.mp3` (the file as the timeline) | `song.mp3: invalid utf-8 sequence of 1 bytes from index 0` (the bytes were read as an EDL) | the file opens as a one-track audio timeline (A1, the whole file) |
| an EDL whose reel is `song.mp3` (`Sources::add`) | `song.mp3: demux: not an MP4 or Matroska/WebM file` | the reel opens; its summary reads `~128 kb/s` (the built MP3's bit rate) |

A bare file the door refuses is refused by name: `demux: bare audio (<format>): <what>`, for example
`demux: bare audio (aiff): 9 channels, outside 1..=8`.
