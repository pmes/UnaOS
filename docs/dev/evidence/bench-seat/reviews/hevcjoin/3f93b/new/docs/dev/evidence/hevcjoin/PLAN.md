# HEVCJOIN — one hevc_core from two (LEDGER SR10770)

Ours: exec-readfix 8f1fd0a29. Theirs: exec-rmbp-sizeread 343eedc9f. Written before the code; what the build changed is at the end.
Both sides read by diff. The files the two have alike are marked "the same".

## 1. The files of `unaos/libs/media/hevc_core/src`

| file | taken from | each bound, and whose |
|---|---|---|
| cabac, inter, intra, level, palette, ps, sei, slice, tables | the same | the ranges of every header number (SR2080, SR10753) are in both |
| nal.rs | ours | `each_length_prefixed`: units one at a time, no list of them |
| transform.rs | theirs, whole | none; the 32-bit transform (SR1684) |
| ctu/palette_cu.rs | theirs, whole | the palette's own (the same code, moved) |
| ctu.rs | joined | ours: a charge for each coding tree block, for the call. Theirs: `ctbs_left`, for the film; the palette's code is out of it |
| budget.rs | gone | budget_core's `Meter`; its three numbers go to limits.rs as below |
| limits.rs | joined | ours: costs, records, sets, slices, a slice's facts. Theirs: the largest picture (142,606,336, level 7.2), a waiting picture's frame at 3 bytes a sample of the whole picture, SAO's copy and the frame both beside the picture, the film's work and what a byte of it allows |
| picture.rs | ours | the frame is made with nothing beside it (SR10761); `bytes_of` / `bytes` are limits.rs `made` / `picture` / `shown` |
| dpb.rs | joined | theirs: `Dpb::new`, the meter in it, `bytes`, `ask_missing`, MAX_POC 2^29 (ours has it too). Ours: what is held beside the DPB counts in the ask, and a made picture costs a prediction |
| deblock.rs, sao.rs | ours | each edge row and block is charged, SAO's copy is asked for. The names their tests call, without a meter, stay beside them for one picture in hand |
| decoder.rs | joined | ours: unit bytes and buffer, sets, prefixes, filters, hash, `lost`, a call's work, stop, account. Theirs: `Decoder::new`, the film's one count, a slice refused for bytes ends its picture, everything asked before the scans are made |
| lib.rs | ours | `Error::Refused` in place of their sentences |

The adapter (gneiss_pal video/hevc.rs) is ours: no queue, the frames wait in the core (SR2108 in both), a share of work a packet. image.rs: ours.

## 2. What theirs refuses and ours did not

| | input | in the join |
|---|---|---|
| 1 | a picture of 142.6 to 268 million luma samples | refused: no level has one |
| 2 | a film whose work, all told, is past its room and what its bytes allow, however slowly it is played | refused, one count from the decoder's making, in their unit (luma samples gone over, 2^22 a byte, 2^31 to begin with) beside the meter's, which is a call's. To begin with: a sixteenth of the budget's work if that is less |
| 3 | the same film after another budget is given | stays over |
| 4 | the later slices of a picture one of whose slices was refused for bytes | refused: the picture is dropped |
| 5 | a film at the edge of its room, 8 bits, whose pictures wait (3 bytes a sample there, 1 here), or any with SAO's copy and the frame counted together | refused |
| 6 | a film that holds 4 to 12 GiB | NOT taken: see 4 |

## 3. What ours refuses and theirs did not

Work for: 1 a unit's bytes (150 a byte), 2 deblocking and SAO, 3 the hash, 4 parameter sets by their cost, 5 length prefixes, 6 one call by itself (a packet of a
thousand pictures), 7 a prediction at its dearest. Bytes for: 8 the unit's own buffer, 9 the scans and tree records of a picture, 10 a dependent slice. And 11 a shared account or a
live heap that is empty, 12 a caller who left (`Stopped`). All stay.

## 4. Where a bound yields

Row 6. 4 GiB is the number of their `for_host`, not of the decoder; ours is half the free memory, 12 GiB at most, by budget_core, which is frozen. A film at level 7.2's size
(16,384 x 8,704, ten bits) with the six references its level allows holds some 8 GB by arithmetic: a good file, on a machine that has the room. No file of
that size is at hand. Their tests state the 4 GiB themselves.

**What the default room did, 2026-12-30.** At 07:00 the kernel's out-of-memory killer took this session: the test program `conformance` held 9.0 GB, on a
machine where others were building. The decoder was not what held it. The test kept every frame of the stream, then their bytes, then those bytes again as one
list. ExplicitRdpcm_B_BBC_2, 150 frames of 2560x1600, 4:4:4, 12 bits: 5.1 GB of frames and 6.8 of bytes. The decoder at the same stream, its frames taken as
they come, counts 311 MB held at the most, and the whole process has 343 MB resident; nothing that is only counted is allocated. The test now hashes each frame as
it comes and keeps none (SR10773).

The default is still a hazard: half the free memory for one caller is too much where others work, and free memory is asked once. So a caller on a shared
machine names its room (`Decoder::new(budget)`, `HevcDecoder::within`). Every H.265 test here does. What the programs pass today:

- **Stria**: none. `dsp::video` opens `HevcDecoder::new`, which is `room::host()`: half the free memory, 12 GiB at most, one account for the whole process.
- **Facet**: none of its own. `decode_heif` takes the less of `room::host()` and 48 bytes a pixel of the size the file states, and 64 MB: 3.1 GB for 64 million pixels.

Neither is changed here.

## 5. What the build changed

- Row 2 was to be counted in the meter's units. A picture begun and never decoded costs theirs three quarters of a whole one and the meter a twentieth, so
  pictures of 14 bytes would never have ended. So the film has their count and their unit (`limits::FilmWork`), and the meter the call.
- `Decoder::with_budget` is `Decoder::new`, their name, for its six callers. One name.
- What this tree had tested beyond theirs is in tests/budget_hevc.rs and gneiss_pal's tests/tiles_heic.rs, whole; sizes_hevc.rs and sizes_heic.rs are theirs.
- The two sizes files were changed in 8 lines (at 36428ba83, where the cloud's other files are byte for byte): `Refused` imported; `Refused::Bytes`, `Refused::Work`, `TooLarge` (twice) and "over the budget: bytes held" for their
  sentences; `max_output` for `max_pixels`; and 4 GiB written out where `for_host()` was their 4 GiB (sizes_hevc.rs, the film with every reference).
  The last is not a name: `for_host()` here is half the free memory, so the number their test was written for is in the test.
- After that every test names a room (SR10773): `for_host_of(64 << 20)`, 32 MB, for `for_host()`; 1 GB for a picture of 8K; in the six files of the cloud and
  the two sizes files nothing else is changed.
- The review of 577eacd81 (SR10775): row 11's live heap was no longer asked before a picture is made, and is; row 5's three bytes a sample is one where both
  depths are 8, since a good 4K film with four pictures waiting was refused in 512 MB and both parents took it; row 4 holds for a slice whose bytes have no room.
- The fifteen screen-content streams that all three decoders refused decode (SR10774). transform.rs and ctu/palette_cu.rs are therefore the cloud's no more byte for
  byte, nor is the palette writer of tests/common/mod.rs.

Frames a second, best of six turns each, the three decoders one after another, on a machine another build was using (load 9 to 13), release, one thread, the
frames alike by a sum over every 97th luma sample:

| stream | this tree before | the join | theirs |
|---|---|---|---|
| GENERAL_12b_444_RExt_Sony_2 | 26.9 | 32.8 | 33.2 |
| INITQP_B_Main10_Sony_1 | 205.9 | 227.1 | 222.1 |
| WAVETILES_RExt_Sony_2 | 23.3 | 30.1 | 30.5 |

The same three streams at 9e80c4379, after the screen-content cures, 2026-12-30, on the same machine at load 4 to 6 (it was 9 to 13 above, so the two tables
are not to be compared with each other). Twelve turns of three decodes each, the three decoders in a rotating order; frames a second, best and median:

| stream | 577eacd81 | 9e80c4379 | theirs, 343eedc9f |
|---|---|---|---|
| GENERAL_12b_444_RExt_Sony_2 | 45.7, 35.4 | 42.8, 35.5 | 44.4, 35.8 |
| INITQP_B_Main10_Sony_1 | 304, 246 | 301, 236 | 293, 227 |
| WAVETILES_RExt_Sony_2 | 42.4, 32.6 | 39.4, 31.5 | 39.2, 29.9 |

Six turns before those, in a fixed order, had the bests at 44.6, 44.6, 44.5; 301, 294, 304; 41.4, 40.7, 40.5. The differences are smaller than those between
two turns of one decoder. The frames are the same in all three, by a sum. No cost is seen; one under some 5% would not be seen here.

## 6. Where `transform.rs` and `ctu/palette_cu.rs` differ from 343eedc9f's, for the other seat

All of it, by `git diff 343eedc9f 9e80c4379`; nothing after that commit touches the two files. For each rule it was taken out alone, all else as it is, and
twelve of the fifteen screen-content streams decoded: the ones that carry a hash of every picture. "Falls" is pictures that no longer match, or a refusal.

| file, line | theirs | here | fault cured (SR10774) | with this alone taken out |
|---|---|---|---|---|
| transform.rs:227-235 | nothing | `inverse_ycgco`, a function added; the one above it is untouched | 5: a lossy unit's colour transform has no lifting. `act_finish` in ctu.rs takes this one unless cu_transquant_bypass_flag is 1 | ten fall, every picture: Delta_QP_Chroma_QP_Offsets_A, HT_A, HT_B, HT_C, MVRESIDC_A, _B, _C, PPI_A, Slice_ACT_QP_Offsets_A, Zero_and_One_Palette_Size_A. Bipred_8by8_A and PPI_B, which do not need it, stand |
| palette_cu.rs:86-87 | `final_copy = self.eng.bypass() == 1` | `final_copy = self.eng.decision(PALETTE_COPY_ABOVE) == 1`, and a comment | 2: copy_above_indices_for_final_run_flag is coded in the context of copy_above_palette_indices_flag | eleven are refused before their first picture is out; Bipred_8by8_A stands |
| palette_cu.rs:112 | nothing | `let mut idx_idc = 0;` | 3, with the two below | |
| palette_cu.rs:130 | nothing | `idx_idc = raw;` | 3: the index as coded is kept, before it is moved past the one it cannot be | |
| palette_cu.rs:144 | `if copy { 0 } else { map[ic] as u32 }` | `idx_idc` | 3: the first bin of a run takes its context by palette_idx_idc as coded, not by the index it stands for | ten are refused before their first picture is out; Bipred_8by8_A and HT_A stand |

All twelve match by every picture's hash with the rules in, and all fifteen by the md5 of their whole output. PPI_B_InterDigital_2 is the clearest for 2 and 3:
33 pictures that need both and not 5. The other three streams (DPB_Loop_Filters_A, IBF_Disabled_A, _B) carry no hash and were left out of the trial.
`tests/common/mod.rs` differs in the palette writer for 2 and 3, the same two changes from the coder's side.

## 7. Two rules taken from memory (review H10, H11; SR10780)

Answered by the cloud seat on 2026-12-30, from recall: neither seat has the text. Its memory and our reviewer's agree on both, and both were made so. What each was
and what the streams say of it, as asked first (the line numbers are those of 9b4257d0c):

- **H10: applied, and all 15 match.** The rule now asks for a loop filter that may be on. One may be on wherever a stream meets the rule, so no
  stream tells.
- **H11: applied, and all 15 match, both ways.** The transform's offsets stand in the place of the ordinary ones. No stream has both kinds other than 0, so
  none tells; the recalled rule is kept on that footing.
- **One function since: `Pps::two_versions` in ps.rs**, asked by the 8x8 rule and by the picture's own place in the DPB (decoder.rs, which asked
  pps_curr_pic_ref_enabled_flag alone). The place is the second version's by its nature: without a loop filter the picture that is decoded is the one that is
  kept, and has its ordinary place. All 15 match again. The other places that ask the shorter question ask another thing, whether the current picture stands in
  the reference lists: decoder.rs (`with_curr`), slice.rs.

Both readings of each were built and run over the fifteen streams: the twelve that carry hashes match them by both,
and the luma sums of the other three are equal. So **none of the
fifteen tells the readings apart**, and only the text can.

1. **H10, ctu.rs:1151: does the 8x8 rule ask whether a loop filter may be on?** (Now: yes.) An 8x8 block of two different vectors, neither whole, keeps the first alone.
   The code asked pps_curr_pic_ref_enabled_flag and no more. The reviewer remembers TwoVersionsOfCurrDecPicFlag: that flag, and SAO enabled, or deblocking not
   disabled in the PPS, or its override allowed. Counted: the rule was applied 9 times in Bipred_8by8_A_Qualcomm_2, 245 in HT_A_SCC_Apple_2, 5 in
   MVRESIDC_A_MS_2, in no other; a loop filter may be on in all three. What would tell: a B picture with SAO off and deblocking disabled without override.
   decoder.rs:586 had the same shortening for the picture's own place in the DPB, with a SPEC-CHECK mark since SR365.
2. **H11, ctu.rs:1374-1389: do the colour transform's chroma QP offsets stand beside pps and slice cb/cr offsets, or in their place?** (Now: in their place.) The code added
   PpsActQpOffset + slice_act_qp_offset after the ordinary offsets, the clip and the table. The reviewer remembers them in place of the ordinary two, inside the
   clip. Counted, lossy chroma blocks with tu_residual_act_flag 1: Slice_ACT_QP_Offsets_A 2926, HT_A 232, HT_C 219, HT_B 189, Zero_and_One_Palette_Size_A 121,
   Delta_QP_Chroma_QP_Offsets_A 100, MVRESIDC_A 68, _B 64, _C 62, DPB_Loop_Filters_A 18, IBF_Disabled_A 14, PPI_A 13; none in Bipred_8by8_A, IBF_Disabled_B,
   PPI_B. In not one of them is pps_cb/cr_qp_offset + slice_cb/cr_qp_offset other than 0, and not one gets another QP by the other reading. What would tell:
   that flag, and pps_cb_qp_offset 6.
