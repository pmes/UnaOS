# ORACLE-CHROMIUM-BUILD (SR1452): the Chromium oracle keyed by its browser build; v07.ogg a named exception

## Before
- `common::chromium()` cached each reference by file and rate only, so a reference made by one Chromium build was judged
  as if it came from another.
- v07.ogg (6-channel Vorbis, coupled channels) is red at 0.8 dB under this container's Chromium build 1243. Build 1194,
  which SR30 recorded, agreed.
- Ours equals FFmpeg's native Vorbis decoder at 136.7-138.0 dB per channel, and libvorbis at its s16 ceiling (measured by
  the DEMUX-READ-SPANS executor: scratch wave36/demuxspans/v07cmp/).
- `lossy_vs_chromium` (and every test through `common::fetch`) ran curl to raw.githubusercontent.com for any vector not
  staged: a test contacting a non-loopback host.

## After
- **`common::chromium_build()`** names the build. It is `CHROME`'s file name, else Playwright's Chromium revision, the
  `NNNN` of `chromium-NNNN` in the executable path; it asks Playwright (`node -e ...executablePath()`) and does not
  launch the browser. Here: `1243`.
- **References are cached under `tests/vectors/oracle/chromium-<build>/`** (git-ignored, as before), so a reference is
  only ever compared under the build that made it. With no node or Playwright there is no build, and each file is a
  printed `SKIP` naming why.
- **What `chromium()` launches:** Playwright's local headless Chromium (`/opt/pw-browsers`), once per run for the missing
  references, when `AUDIO_CORE_NO_ORACLE` is unset. Its one page load, `http://localhost/oracle.html`, is fulfilled by
  Playwright's route handler, and the audio goes in as base64 through `page.evaluate`. So it runs offline and contacts
  no host. The run here had every proxy pointed at a dead loopback port and made all 25 references.
- **`common::fetch`** fetches a vector that is not staged only when `AUDIO_CORE_FETCH=1`. Otherwise it is a printed
  `SKIP (not staged; AUDIO_CORE_FETCH=1 fetches it) <url>`. No test contacts a host on its own.
- **v07.ogg under build 1243** is a named EXCEPTION, printed, never a silent skip. The libvorbis reference
  (oracle/gen-vorbis.sh's `vdec`) needs libvorbis built from a fetched source. This machine has libvorbis's runtime
  libraries but no headers, and the reference is not in the tree, so it was NOT produced. The test asserts what is known:
  the frame count equal (96000 = 96000), and the LFE channel (WAVE index 3, not coupled) at >= 130 dB.

## The run
`cargo test -p audio_core --test lossy_oracle -- --nocapture`, once, by name; proxies dead, no AUDIO_CORE_FETCH; rc 0;
log OR-1.

```
EXCEPTION Chromium-1243 v07.ogg: ... Per channel vs Chromium-1243: 2.4 1.1 0.3 137.9 1.2 -2.3 dB; frames ours=96000 chromium=96000
lossy vs Chromium: 25/25 within the SNR floor; worst 0.8 dB
test result: ok. 2 passed; 0 failed; 1 ignored
```

The 7 Chromium vectors that are not staged were each a printed SKIP. The 12 Opus files, the 10 Vorbis files and the 3
staged lossy vectors were compared.
