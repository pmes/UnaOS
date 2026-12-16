# FILEFACTS (SR1416): the editor's host Source opens a bare audio file through the Player's own decoder

Base: exec-rmbp-striahostroads 6190d0a42 (SR1417). MEASURE: PASS with conditions C1-C8 (the coordinator's message).

## Measured at 6190d0a42
- **The editor's import** (`Sources::from_media`, nle.rs) opened only what demux_core's `probe` knows (Matroska, MP4) or a
  WAV (SR889). Any other bytes returned `Ok(None)`: "the caller reads them as an EDL".
- **`Media::open`** had two doors: `Demuxer::open_wav` and `Demuxer::open_indexed`.
- **The Player** (media.rs `open_audio_file`) opens bare files through `audio_core::Decoder::open_bytes`. Its `sniff` names
  wav, aiff, flac, ogg, mp3, adts and mp4, and it guesses MP3 for unknown bytes.
- **What a person got for a bare MP3** (sentences.md):
  - given to `nle` as the file: `<path>: invalid utf-8 sequence of 1 bytes from index 0`;
  - added as an EDL's reel: `<path>: demux: not an MP4 or Matroska/WebM file`.

## The rule (as built)
- **C1, one predicate.** `audio_core::bare_format(bytes) -> Option<Format>` (additive, beside `sniff`, 11 lines) answers
  for the five formats, AIFF, FLAC, Ogg, MP3 and ADTS. It answers `None` for WAV, MP4 and Unknown, so unknown bytes are
  never guessed as MP3. nle.rs asks it only of bytes no demuxer and no WAV door takes (`bare_of`). The Player's
  `open_audio_file` is unchanged.
- **The third door, `Media::open_bare`.** The bytes are held once (`Arc`). audio_core's `Decoder` is opened over them with
  no copy (`ArcReader`). The rate and channels are checked against `BARE_RATES` (1..=768000 Hz) and `BARE_CHANNELS`
  (1..=8, the WAV door's own), and refused by name outside them. Then the length:
  - the container's statement (FLAC STREAMINFO, AIFF COMM, Xing/Info frames, LAME delay and padding);
  - else what the decoder's own index walk learns (ADTS header walk, Ogg last granule);
  - else a counting decode into one 4096-frame buffer, stopped past the caller's limit (`Sources::set_bare_max_secs`,
    default `BARE_MAX_SECS` = 24 h).

  A length past the limit is refused by name, giving the frames and the seconds. The Media's `demux` is a one-frame WAV
  table stating the rate and channels: every existing track-fact reader (peaks, render facts, the edit-list lay) reads it
  unchanged. The length, the runs, the byte length and the summary's bit rate are the bare file's own.
- **The runs.** `Aud` and `HostAud` read through one `Feed`: a demuxer's packets as before, or `Feed::Bare(BareRun)`. A
  BareRun opens at the sample at or before its start, from audio_core's decoder, and hands on 4096-frame blocks whose
  `pts_ns` is the sample count (floor ns, which rounds back to the same sample).
  `keyframe_ns` of a bare source is `t`: every sample is a start, and the door pre-rolls itself.
- **C2, exactness (no tolerance).** A run seeks through `Decoder::seek` only when the codec's restart is sample-exact AND
  the point audio_core returns is `exact`. Then it decodes and drops up to the start. Otherwise it decodes from the top and
  drops up to the start: exact by construction, its cost the distance.

  | format | the decoder's seek (`filefacts_seek_points_measured`, target 300 ms) | the door |
  |---|---|---|
  | FLAC | `flac`, exact (frames independent: no pre-roll) | seeks |
  | AIFF | `pcm`, exact (no pre-roll) | seeks |
  | Ogg Vorbis | `ogg`, exact (one packet of overlap pre-roll, container.rs) | seeks |
  | ADTS AAC-LC | `adts`, exact (one frame back primes the MDCT overlap; 2 frames walked) | seeks |
  | ADTS HE-AAC | the output rate is twice the header's (implicit SBR); SBR state not proven rebuilt | from the top |
  | MP3 | `cbr`, NOT exact (Xing/CBR points are estimates within a frame; the bit reservoir reaches up to 511 bytes back, more than the two pre-roll frames at a low bit rate) | from the top |
  | Ogg Opus | a pre-roll that converges, not bit-exact | from the top |

  The test (`filefacts_render_from_any_point_equals_the_whole_render`) renders from 7 points per format (1, 7, 1151,
  3463, 4097, the middle, the last 100), on a timeline whose tick is one sample. Each equals the same samples of the whole
  render, byte for byte, for all five.
- **C3, first sample and length.** On a one-sample-tick timeline the whole render IS the Player's decode
  (`Decoder::next`), through the mix's one quantisation (`to_i16`). Its length is the decode's length, and the first 64,
  the last 64 and every sample are equal, for all five formats. The MP3 carries an Info frame and a LAME tag (delay 576,
  padding 1000): 40 frames x 1152 - 576 - 1000 = 44504 samples, the Player's own. The ADTS fixture's priming and the Ogg
  pre-skip and end trim are the decoder's, unchanged. The Player was not found wrong anywhere.
- **C5, channels and rate.** The existing rules are unchanged:
  - a mono MP3 beside a stereo reel is on both sides at unity;
  - a 48 kHz FLAC on a 44.1 kHz project renders byte-equal to the WAV door's reel of the same samples (the same resampler);
  - a 4-channel reel alone makes a 4-channel project (pinned), and beside a stereo reel it is refused by name
    ("no downmix for that many channels").
- **C6, fixtures.**
  - FLAC (VERBATIM frames with real CRCs), AIFF and MP3 are built in the test. There is no encoder for them in the tree.
    The MP3 is MPEG-1 Layer III with count1 table-B spectra, frame-varying gains and signs, and no scale factors.
  - ADTS (a01.aac) and Ogg Vorbis (v01.ogg) are the repo's audio_core fixtures.
  - Nothing is fetched. The suite ran with every proxy pointed at a dead loopback port.
- **KERNEL LINES THAT STOP COMPILING:** none. audio_core gains one pub fn. Searched at a764e87ca: no `bare_format`
  anywhere, and the one glob re-export (gneiss_pal `dsp::audio`) adds a name nobody else defines.

## Owed
- **MP3-EXACT-SEEK:** an audio_core restart at a frame from a header-walk index, with a pre-roll that covers that frame's
  `main_data_begin` and one granule of overlap. Until then an MP3 run decodes from the top (cost.md).
- **BARE-COUNT-BY-HEADER:** an untagged MP3's length from a frame-header walk instead of a decode, proven equal to the
  decode's length.
- **OPUS-FIXTURE:** an Ogg Opus file in the tree, to measure that door (it decodes from the top today, exact by
  construction).
- **HEAAC-FIXTURE:** an HE-AAC ADTS file, to measure whether its seek can be trusted.
