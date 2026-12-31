exec-hevchold 40b0fd397: ACCEPTED WITH NAMED CHANGES
(lanebench, 2026-12-31. For HEVC only, and for this sha only.
The 8 hevc_core lines of 40b0fd397..bd3c65958 are unread by me.)

A. Does anything that played whole at 6d0a670f3 now lose, hold
   or end? One shape only: a sample of its own made of nothing
   but units of reserved or unspecified types, or of a slice of
   layer 1 or above. Everything else that was whole is the same.
B. Does anything torn still show a picture as good? Yes, one new
   finding (N1): an entry picture's sample that is empty, holds
   no slice, or is not in the file. All else is as you wrote,
   with the known joined slices of H41.

NAMED CHANGES

N1. Medium. An IDR sample of size 0, or of an SEI or parameter
    sets alone, gives no loss and leaves the references. The
    next P names POC 0. If the group before kept its own IDR to
    its end (groups of 2; groups of 4 that keep it), the OLD IDR
    answers: a picture that is none of the film's is shown, Ok,
    counted 0. 26 of 70 such tears on my films, each cause. Same
    with the sets in the sample and the IDR's slice zeroed, on
    the Annex B road (5 of 578). So SR10967's "still caught by
    what needs it" is not true at an IDR, and HEVC-CYCLE-GAP
    needs ONE missing sample there, not 16: an IDR sets the
    order count back. 6d0a670f3 did the same. It is no step
    back. Cure to weigh: the packet says `keyframe`. A key
    sample without a slice is a lost picture unread (lose, cut).
    A writer that marks a sample of sets alone as key, and the
    IDR next, would pay one count; letting go of the references
    without a count would cost it nothing. A sample that is not
    in the file at all stays unseen; its times could tell.
N2. Low. The false loss of A. H.265 7.4.2.2 has a decoder ignore
    reserved types, so such a sample is as an empty one. Yours
    counts it and drops every reference: with one IDR and 39
    trailing pictures one such sample costs all that follow.
    Your test pins it for type 41. I know of no file that has
    one; to leave it so is a fair choice, if it is a written
    one.
N3. Low. An empty or SEI-only sample inside a group: Stria's
    frame at its time is the last picture again, not counted and
    not marked. Only what needs it is.

WHAT WAS RUN (sealed, 6 GB, two crates and then the callers)

 1. hevc_core, dev and release alike: 230 passed, 20 not run, 0
    failed. The 20, for want of vectors: amp_a_samsung_7,
    amvp_a_mtk_4, cip_a_panasonic_3, dblk_a_main10_vixs_4,
    dblk_a_sony_3, initqp_b_main10_sony_1, ltrpsps_a_qualcomm_1,
    merge_a_ti_3, merge_f_mtk_4, mvclip_a_qualcomm_3,
    mvedge_a_qualcomm_3, poc_a_bossen_3,
    rext_vectors_decode_or_are_refused_by_name (64 streams),
    rps_a_docomo_5, sao_a_mediatek_4, tmvp_a_ms_3,
    wp_a_main10_toshiba_3, wp_a_toshiba_3,
    wpp_a_ericsson_main10_2, wpp_a_ericsson_main_2.
    Your 250 of 250 vectors are therefore not confirmed here.
 2. sizes_heic 6 passed, 2 ignored (SR2113; both pass when
    asked for, release). tiles_heic 13. 0 failed. Both profiles.
 3. The callers all build without the browser crates.
    Passed / ignored / failed:
      stria 1923 / 12 / 4, and 12 NOT RUN besides
      nle 67 / 0 / 0       play-check 9 / 0 / 0, 2 NOT RUN
      gneiss_pal lib 126 / 0 / 0
      timeline_core 1916 / 1 / 0 (dev; the others release)
      export_core 39 / 2 / 0
      thumb_core 27 / 1 / 3    matrix thumbs 10 / 0 / 1
    The four of stria fail the same way at 6d0a670f3:
      striaentryusage_bare_word_refused_with_usage,
      a_two_hour_cueless_reel_adds_by_its_head,
      playerface_one_open_one_parse_by_the_reads,
      a_track_that_states_no_size_plays_at_its_pictures_size.
    The four of thumb_core and matrix read a git-ignored mp3
    that is not here:
      amberthumbs_cancel_stops_within_one_read,
      amberthumbs_sound_2h_strip_reads_its_windows_only,
      amberthumbs_sound_in_a_container_and_its_budget,
      amberthumbs_host_picture_film_sound_text.
    They should say NOT RUN. The other NOT RUN names are
    in not-run.txt.
 4. Your six test files are in line 1. 80,000 pictures in one
    sample: 0.22 s, +19 MB (6d0a670f3: 0.17 s, +19 MB); linear.
    The overlap streams are refused, the control is accepted.
    H41 as at bbd6324f7: all refused but two IDR halves in one
    sample, which are stored as one, as your comment says.

A, THE DIFFERENTIAL RUN (differ.rs.txt, both decoders linked)

 5. 14 films by your kit, on both roads: the same in every
    sample and at the same call. One more unit or sample of 27
    kinds at every place: sets again, one set, SEI, delimiter,
    filler, ends, empty, layer 1: the same, but for N2.
 6. 581 sessions recorded from your own tests, played again (42
    over 256 KB left out): the same, but for N2's shapes and
    pictures over a reference that is not there.
 7. Mutations, 30 minutes, overflow checks on, 476 seeds:
    1,229,085 films, 0 panics, slowest 0.82 s.
      255,824 played whole at 6d0a670f3. Of these
      222,495 the same, sample for sample, time for time
       33,329 told as a loss, every one with "an access unit
              without a picture" (N2, or a slice whose type a
              flipped bit made a reserved one: a true loss)
            0 other pictures without a loss told
      116,058 over a made-up reference then; all told now
      852,052 an error then; 5,151 refused by one of the two
 8. A film that begins with P pictures and never has an entry
    picture (cut from a gradual refresh) was shown over a
    made-up one, 24 of 24. Now none is shown, and it ends by the
    bound. You name this HEVC-NO-IRAP only for after a loss.

B, THE TEARS (torn-films.txt, torn-tests.txt)

 9. 31,196 single tears over 26 runs of my films and 172 of your
    tests'. Not one wrong picture from a slice dropped, cut
    (half, 2 bytes, 1 byte, to its header), half zeros, zeros
    with its length kept (but N1's Annex B case), a sample of
    zeros, cut in half, half zeros, or a lost reference one or
    three pictures back. The old one showed wrong in thousands.
10. Shown wrong, besides N1: a dependent segment of another
    picture (you say so), an independent one that agrees in
    every field, and a whole slice of another picture put in
    this one's place with a fitting POC. No field tells these.
    Only a picture hash would, and no caller reads its verdict.
11. Back at the next IDR or BLA in every case. The clean
    pictures after it are all right.
12. The count is right for every tear that leaves bytes. It is
    one short where the sample is absent, empty, or has only
    sets or an SEI left. It is one more for a torn RASL picture
    that was not to be shown anyway.
13. A sample refused (bytes, work) is counted, and shuts out the
    old references: right (refused.txt).

THE BOUND (bound.txt, stria-probe.txt)

14. 600 lost in a row: goes on. At the 601st the call's error is
    the film's end. The core itself does come back at a later
    IDR if someone still asks it.
15. All lost from the first: Stria shows black in the stream's
    size, every frame marked, and ends with the decode error.
    Up to 16 held frames before the end are not given out: 584
    of the 600.
16. Every sample EMPTY from the first: no frame, no count, "ran
    out before its clip". An error, not a hang.

BY READING

17. The state is in hevc_core's Decoder: lost_run, lost_all,
    cut, begun, holds. "Needs that picture" means its reference
    picture set's Curr lists, not what its blocks use.
18. The count goes by VideoDecoder::lost_pictures to DecodeSwap,
    the editor's run, the render report, export, nle, play-check
    and the Player's MediaInfo. Marked: the preview, the still,
    export's words. Not told live: the Player's own line, which
    goes out at the open (your PLAYER-LOST-LIVE). Thumbnails
    skip to the next key sample.
19. Nothing weakens what I marked before: the hole rule and the
    H41 comparison are unchanged; `absent` is at most the
    reorder depth; black asks the one room first; a needed
    reference that is missing is no longer made, so less is
    charged, not more.
