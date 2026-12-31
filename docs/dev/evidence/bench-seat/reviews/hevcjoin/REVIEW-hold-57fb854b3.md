# Review of exec-hevchold 57fb854b3 (delta 6d0a670f3..57fb854b3, 3 commits, SR10875-SR10877)

All READ, by SHA. Nothing was built, run or tested; every failure below is derived from the code, none was reproduced.
What the Recommendation says is from memory. Line numbers are at 57fb854b3.
Paths: `hv/` = unaos/libs/media/hevc_core/src, `gp/` = libs/gneiss_pal/src/dsp/video, `st/` = handlers/stria/src, `tc/` = unaos/libs/media/timeline_core/src, `th/` = unaos/libs/media/thumb_core/src.

## Verdict

**Merge into the tree that already holds 6d0a670f3: yes, with cures.** One HIGH (P1), four MEDIUM (P2-P5), nine LOW.
Nothing found is worse than the base for the same stream. P1 is where the new promise ("what needs a lost picture is not shown, and is counted") does not hold.
P1 should be cured before the merge; P2-P5 may follow at once behind it.

## HIGH

**P1. A sample that holds no slice and gives no error is not a loss, so what needs it is decoded over a made-up picture and shown as good.**
- hv/decoder.rs:396 counts a loss only if `first_err.is_some() && !self.sliced`. h264_core/src/nal.rs `each_length_prefixed` skips units of length 0 and answers Ok.
- So a sample of zeros whose size is a multiple of the length prefix (the usual face of a bad disk block) gives Ok: no loss, `gap` stays false. The same holds for:
  - an Annex B packet of zeros (hv/decoder.rs:344-368: no units);
  - an empty packet (gp/hevc.rs:63);
  - a slice whose type byte was turned into a reserved, ignored type (hv/decoder.rs:593).
- The next picture finds its reference missing with `gap` false: `generate_missing` (hv/dpb.rs:187, :208), concealed, shown, referred to until the next IDR. `lost_pictures` stays 0, the export says nothing.
- If the lost one was an IDR, `cut` is not set either: the next pictures are read on the old POC line and may find old pictures.
- Smallest cure: in `decode_sample` and `decode_annexb`, a call that met no base-layer slice and no parameter set is `lose(None)`, error or not; the empty packet in the adapter likewise. The adapter goes by the count, so the answer may stay Ok. Parameter sets are exempt because `DecodeSwap::reseed` (st/decode_swap.rs:212) feeds sets alone.
- Wider cure, the seats' to decide: 8.3.3 makes up references only for a BLA or CRA with NoRaslOutputFlag 1. Once an IRAP was decoded since the last reset, any missing "Curr" reference is a loss, known or not. That also catches a sample missing from the file, but it turns round SR700's concealment and its tests.

## MEDIUM

**P2. After pictures whose headers were not read, a reference can be matched to the wrong old picture.** hv/decoder.rs:277, :672-681.
- A picture lost before `picture_order` leaves `prev_tid0_poc` as it was. When the number of POCs lost that way is a multiple of MaxPicOrderCntLsb, the next picture gets an old POC, and its references are looked up among the old pictures, which are still held and still marked. If found, it is decoded over the wrong picture and shown as good.
- MaxPicOrderCntLsb may be 16; at 256 a run still fits inside LOST_RUN = 600.
- Second road: after an end of sequence (:575-579) a CRA whose header is not read does not set `cut` (only 16..=20 do), although it starts a new POC line.
- Cure: count the pictures lost with `begun` None since the last `picture_order`; at 8 (half of the smallest MaxPicOrderCntLsb) set `cut`. And `cut |= self.first_picture`.

**P3. The black picture has its own small size, and under the Adopt policy that size goes out.** st/nle/mod.rs:424-431; tc/render/video.rs:573-580, :626.
- `black` shrinks the track until the longer side is at most 256: 1920x1080 gives 240x135. With Letterbox, Fill or Stretch it is fitted, and no one sees it.
- The Player sets Adopt on its reel (st/nle/road.rs:178), so its first frames go out as 240x135 and the size changes at the first good picture.
- In an export with a reel set to Adopt, the raw encoders latch the first frame's size and letterbox every later one into it (unaos/libs/media/export_core/src/enc.rs:195-198). A first group lost there gives the whole film at 240x135. The H.264 encoder's behaviour here was not followed.
- The tests use 32x32, where nothing is shrunk, so they cannot see this. The grey picture before had the same shape, but stood there more rarely.
- Cure: `size()` of a lost picture without a held one answers the track's size (or make the black at the track's size). Test at 640x360.

**P4. A still saved from the editor may be another moment, and nothing says so.**
- `save_frame` (st/nle_face/nletransitionface.rs:650-656) goes through `frame_in` (st/nle_face/undostatusjump.rs:343-344), which drops the report: `Ok(_) => Ok(sink.0)`. The person reads `frame: <name>`.
- The same road feeds the preview, a frame step and what is measured on the preview: a step onto a lost picture shows the held one, unmarked.
- Cure: `frame_in` hands `lost_pictures > 0` on; `frame:` adds "stands for a lost picture", the preview puts a word on the message row.

**P5. The Player counts, and no face reads it.** `MediaInfo.lost_pictures` is written at st/media/road.rs:86 and read by nothing in handlers/ or vessels/ but the tests. In playback the person sees a still picture with sound going on, and only the log says why.
Cure: one word in `summary_line` or on the player's line when it is above 0.

## LOW

**P6. A picture may wait longer than 16 packets.** st/nle/mod.rs:495-507. The comment takes A.4.2's 16 pictures for 16 packets. A picture may wait while any number of unreferenced ones, shown before it, are decoded. Then the lost one's time goes out first, and good earlier pictures behind it are passed unseen by `show` (tc/render/video.rs:437-446). It needs more than 16 pictures between two anchors that do not need the lost one: rare. Cure: age counted against the stream's own latency, or the age rule dropped where a good picture is still to come.

**P7. Thumbnail: a good first picture is not found when the next one is torn.** th/poster.rs:36, :52. With reordering the first IDR waits in the decoder; the second sample is torn, `lost()` is true, all up to the next keyframe is skipped. In a film with one keyframe the answer is no thumbnail, though the IDR is whole. No worse than before (the error ended the search). Cure: a flush at the search's end. The test has reordering 0.
Also: a Matroska without a second keyframe is read up to the byte cap (:34-38 reads what it skips).

**P8. Damage that reads as "not supported" still brings the test pattern, not the last picture.** st/decode_swap.rs:123-136; gp/../video.rs:106-112. A parameter set in the stream with one bad bit can answer `Unsupported` or `Refused::Output`, even where the picture's slices are whole. The film goes to the stand-in until the next keyframe, not counted as lost. As before this change, but it is a hole in the one rule. Cure: where the decoder has already shown a picture and the active set is unchanged, treat it as Corrupt.

**P9. The counts.** `Report.lost_pictures` counts steps, not pictures (tc/render/video.rs:362, :389): a 24 fps film on a 60 fps timeline counts one lost picture two or three times, a mix of two lost reels counts two for one frame. The export's word "frames" is right except for the mix; `nle: pictures lost=` and `MediaInfo` say "pictures". `MediaInfo` is not set back at a seek, so a region played twice counts twice; the doc says "so far in this play", so that is defensible.

**P10. The export's word.** It is at the end of a long message line (st/nle_face/surfaceid.rs:876), and the next queued export's line replaces it. tools/nle says it on stderr (:187, :230); the JSON line on stdout does not have it, and the exit status is 0. Cure: `"lost":n` in the JSON; the words first on the face's line.

**P11. A broken CRA leaves the old `skip_rasl`.** hv/decoder.rs:619, :664-666. A later CRA whose header was not read keeps the first CRA's flag; its RASL pictures are dropped with Ok, neither shown nor counted. Cure: in `lose(Some(21))` with `begun` None, `skip_rasl = false`.

**P12. A broken length costs all up to the next IRAP picture.** hv/decoder.rs:376-379 -> `lose(None)` -> `cut`: the whole buffer is let go of. Right by caution (it may have been an IDR), but dearer than "only what needs it". The same when a packet's work runs out before the first unit. After such a `cut` good pictures held for output go out early, so a later self-contained picture of lower POC may come out behind them.

**P13. `black` on a full-range track** is luma 16, which is dark grey there (st/nle/mod.rs:429). Cure: 0 where the track says full range.

**P14. Small ones.** One log pair for each change of state (st/decode_swap.rs:108-113): a stream of good, lost, good, lost writes a line a picture. tools/play-check (:145) no longer sees a broken H.265 packet as an error and does not print the count. `Dpb::absent` is outside the budget, but holds at most 16 numbers.

## What the person sees

| Case | Picture | Sound | Told |
|---|---|---|---|
| One torn picture mid-film | the last good one stands, up to the first picture that needs nothing lost (only its own time if nobody needs it) | goes on | export and `nle` yes; Player and saved still no (P4, P5) |
| The same, the sample all zeros | nothing at its time, then **smeared pictures** to the next IDR | goes on | **no** (P1) |
| Torn IDR | the last picture of the group before, for the whole group | goes on | as row 1 |
| Loss at the first picture | black to the next clean IRAP; in the Player at a small size (P3) | goes on | as row 1 |
| Seek into damage | group's IDR good: the last good picture before the target. IDR torn: black to the next IRAP, never the old scene and never garbage. Played through, the same moment shows the last good picture instead | goes on | as row 1 |
| Seek out of damage | clean: `reset` clears `gap`, `cut` and the run | goes on | - |
| End of file in a gap | held to the end | to its end | as row 1 |
| Every picture torn | black; the film ends with the decoder's error after 600 | up to there | the error |

## The questions

**1. The wait state.** Apart from P1, P2, P11 it is right.
- A missing reference is found from the RPS: StCurrBefore, StCurrAfter and LtCurr (hv/dpb.rs:177-210), so long-term and sub-layer references are covered alike. A missing "Foll" entry does no harm: the picture that uses it asks again. The marking is applied before the refusal, as it must be.
- A picture lost for want of a reference is never stored, so nothing that descends from it is held. A picture that names a lost one in "Curr" and does not use it is lost too: the cautious side.
- CRA as recovery: it is decoded; RASL pictures are lost exactly when a reference is missing, and shown when all are there. That is better than skipping them all, and allowed, since the CRA is not the first picture. RADL are kept.
- Order: a lost picture with a known POC goes through the output order as nothing (`absent`), so good ones before it leave in turn. No older picture after a newer one was found, except P12.

**2. The bound.** Counted per picture. One good picture sets it back, so one good and 600 lost for ever goes on for ever: a slide show with sound, each packet held to its own work and the film to its total. Memory is flat: `absent` at most 16, `Vid.lost` at most 17, no decoded picture is kept in a loss. Pictures lost as too heavy (`Heavy`) are not ended by the bound, as before.

**3. Sync.** A lost picture stands at its own pts (`again`), so variable rates are kept, and the clock and the sound are not touched. Reordering: sorted by time before the next good one (P6 is the exception).

**4. Callers.** P3, P4, P5, P7, P10. `picture_size` (st/nle/engine.rs:743) rightly passes over lost ones. A thumbnail of a later moment is not marked: by design.

**5. Black and stills.** Black before the first good picture is right; grey was not. Stills are right: `heic_tile` (libs/gneiss_pal/src/dsp/image.rs:359-368) uses the core itself, answers every error, and wants exactly one picture.

**6. API.** Only additions: two trait methods with defaults (`VideoDecoder::lost_pictures`, `FirstPicture::lost`), one on `Picture`, fields on `MediaInfo`, `RenderReport`, two `Report`s. All literals of these structs in the tree either name the field or use `..`; no caller was missed. The kernel does not use gneiss_pal; user-stria has no H.265 decoder and takes the defaults. H.264, VP8, VP9, AV1 are unchanged: **a torn H.264 packet still ends the film.** Counters: u64, no overflow; not set back by `reset`, which is right, since callers take differences on one decoder. No sharing between threads was added.

**7. Tests.** Strong: the render and the Player compare every frame with the clean run byte for byte, each picture with its own luma, so "the LAST good one" is really asserted; every pts and its distance to the clock; the counts.
Weaker than said:
- the sound is compared for 50,000 of 57,600 samples, so for "the last group" (from 48,000) hardly at all;
- the 600 bound in Stria is "500 to 600 frames";
- the thumb_core test has a decoder that is not real, and reordering 0.

Missing: a seek into and out of damage, variable frame rate, a zero-filled sample, a film larger than 256, a backward step, a CRA through Stria.
The failures said to be the same on the base: the thumbnail ones fit. Their mp3 and m4a are under audio_core/tests/vectors, which is git-ignored (audio_core/.gitignore:1). The two read-count pins I could not identify; the diff changes no demuxer or read path in Stria, so a link is unlikely, but **that they fail on 6d0a670f3 is the author's word, not checked.**

**9. House rules.** No new panic path: the subtractions are on counters that only grow, no new indexing on stream values. No guarded file touched. New allocations: P14 and one small black frame on the caller's side.
Commit 897283446 alone fails `--locked`: its Cargo.lock has Matrix's `h264_core` and `hevc_core` lines, whose Cargo.toml lines come in 57fb854b3. Harmless at the tip, a trap for a bisect; move the two lock lines if the branch is rewritten anyway.

## 8. The two IDR halves: verdict

**Already cured for every caller in the tree; nothing to do but the comment.**
- The decoder does know the packet's end. `decode_sample` ends the access unit itself (hv/decoder.rs:399), and the adapter calls `end_access_unit` after each Annex B packet (gp/hevc.rs:72). So a picture not whole at its packet's end is closed and lost there, and a slice in a NEW packet never finds it open. The last case of `a_slice_of_another_picture_is_not_joined` pins it.
- What can still join is two halves inside ONE packet. In MP4 and Matroska one sample is one access unit, so that takes a file whose sample table is wrong, or was made from a stream already damaged. The slices cannot tell; a prefix SEI or a PPS between them could (H47 of the last review).
- A container that splits an access unit over packets (a transport stream, a raw .265 cut anywhere) is not opened by demux_core: its formats are MP4, Matroska, WebM, WAV. If one comes, its demuxer must put the unit together; as it stands each part would be lost, not joined.
- `decode_annexb` and `decode_nal` called directly do not end the picture. Only tests do that.

## Not read

- The Recommendation's text; the author's logs; whether it builds.
- hevc_core's ctu, inter, intra, palette, sao, deblock; most of ps.rs.
- The H.264 encoder's answer to a change of size; what the Player's shell does with a frame of another size (P3).
- The other test files of Stria beyond a search.
