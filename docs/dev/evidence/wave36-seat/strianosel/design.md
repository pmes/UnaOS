# STRIANOSEL (LEDGER SR1338) — design for MEASURE (executor strianosel, cut 3644fd3ee, branch exec-rmbp-strianosel)

ALIGN:
(a) CODEX handler: **Stria** (docs/CODEX.md §2, A/V, "Premiere, VLC": the Studio). The arc is the editor's answer to a key
    or word pressed with NOTHING selected, which is editor behaviour a person sees on both faces.
(b) BP-shape-2 / BP-handlers-4 / R104: the rule lives in ONE no_std core, **`unaos/libs/media/timeline_core`**, inside
    `EditorState::verb` (editor.rs:2145, "THE verb dispatch both faces call"). Its two callers, unchanged in this arc:
    the host face `stria::nle_face` (`Face::verb` nle_face.rs:5044 -> its `verb_unnamed` -> `self.state.verb(v)` at
    nle_face.rs:313; the key road's `Route::Editor(w) => self.state.verb(w)` at :575) and the on-UnaOS face, the kernel
    Player's EDL mode (`unaos/crates/kernel/src/video/vplay.rs` `edit_key` :2033 -> `edit_word` -> `EditorState::verb`;
    STRIA.ELF later). Lines outside the core: NONE in the base design. Two OPTIONAL host grants are asked below (G1, G2):
    each is face-only (the host message row reading a core accessor), never behaviour.
(c) Rows kept, each checked against the planned diff:
    - BP-handlers-4 (handlers.md:16): the rule, the kind table and the resolver are timeline_core code; no host or kernel
      line carries any of it.
    - BP-handlers-14 (handlers.md:26): `EditorState` still edits ONLY through timeline_core's ops via the ONE `commit`
      (the resolver lends a clip as the selection, the existing arm commits); "the verbs are ONE `EditorState::verb` both
      faces call" is where the rule sits. The sheet's kernel clause ("a key edits the clip at the playhead on the top
      video track that has one") stays TRUE of the kernel at this cut (no kernel file changes); a BP-handlers-14 clause
      for the new rule is proposed as an OWED in-place edit for the seat's fold (handlers.md is at its 119-line cap and
      is not in my file list).
    - BP-shape-2 (shape.md:12): one no_std core both rings link; `cargo build -p timeline_core --no-default-features`
      with a go-red is the per-commit leg.
    - BP-handlers-2 / BP-shape-9: the purpose read from CODEX §2, not a README.
(d) LAWS: §0 (write down what Peter said; my reading is marked as mine; R136 recorded verbatim with "(the seat's
    reading)"), §3 (one arc, ledger row at the end of LEDGER.md, evidence in docs/dev/evidence), §4 (executor builds its
    own fixture, no battery, no kernel/QEMU), §5 (verification by execution: go-red by mutation per kind; counts quoted
    with the sha they were taken at; no pipe-laundered verdicts), §8 (R131: measure before the cut, `MEASURE: PASS` in the
    commit body; no claim words).

Peter's ruling (2026-12-03), verbatim, recorded as R136: "whatever others do on nothing selected".

## 0. THE PER-WORD TABLE (the first deliverable)

Measured at 3644fd3ee by a scratch program outside the tree (/root/unaos-bench/scratch/cloud/wave36/strianosel/measure),
the SR1312 method: fixture V1 and A1 hold A[0,20)@0 and B[0,10)@30, V2 holds B[0,10)@30; playhead 5 (inside V1's and A1's
first clip, nothing on V2 there); `selection = None`; `EditorState::verb(word)` for every `Answer::Editor` word of
`timeline_core::keys` ROWS: **198 distinct words** at this cut (SR1312 measured 199 at 30b243bcb). "today" is the call's
result and whether the timeline changed. "after" is COMPUTED, not asserted: the same program emulates the rule below
(kind 3 / track: the resolved clip selected for the one word, then nothing selected again; kind 1: the cut over the target
tracks) and reports the result. "acts on" names the clip or tracks the rule picks in that fixture. A second, host-face
measurement (the same fixture through `stria::nle_face::Face`, the word's own road from `face::route`) gave the same answers
for every word and today's exact host note text; it is quoted where the note changes.

Kinds (the seat's reading of R136, section 1): **1** cut at the playhead on the target tracks (the form named after it);
**2** needs a selection, refuses as today; **3** clip attribute, acts on the clip under the playhead (aim video / audio /
either); **track** a track word (proposal T2, section 1.4); **unchanged** (navigation, view, undo, marks, markers, select,
source, whole-timeline: words that already act with nothing selected, or act on marks / markers / the source / the
selection itself); **OPEN** with its question.

Tally: kind 1: 7 (split, top, tail, top-ripple, tail-ripple, mark-in, mark-out) + split-all (all-tracks form, unchanged);
kind 2: 53; kind 3: 38 (21 video, 12 audio, 5 either); track: 5; unchanged: 92; OPEN: 2. Rows that change answer: 37
(Err -> Ok: split, mark-in, mark-out, the 29 kind-3 rows that act, the 5 track rows) plus top / tail / top-ripple /
tail-ripple whose answer is the same here but whose TRACKS now come from the target (section 1.2); kind-3 rows whose
after is an Err name the clip's own refusal (e.g. `env-del` -> Err(Gain): A1 clip 1 has no envelope point).

| # | word | kind | today, nothing selected (changed?) | after this arc (changed?) | acts on in the fixture |
|---|---|---|---|---|---|
| 1 | `mark-in` | 1 top | Err(NoClip) (no) | Ok (yes) | V1 clip 1, A1 clip 1 |
| 2 | `mark-out` | 1 tail | Err(NoClip) (no) | Ok (yes) | V1 clip 1, A1 clip 1 |
| 3 | `zoom+` | unchanged view | Ok (no) | = today | - |
| 4 | `zoom-` | unchanged view | Ok (no) | = today | - |
| 5 | `redo` | unchanged undo | Ok (no) | = today | - |
| 6 | `delete` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 7 | `home` | unchanged navigation | Ok (no) | = today | - |
| 8 | `end` | unchanged navigation | Ok (no) | = today | - |
| 9 | `undo` | unchanged undo | Ok (no) | = today | - |
| 10 | `prev` | unchanged navigation | Ok (no) | = today | - |
| 11 | `next` | unchanged navigation | Ok (no) | = today | - |
| 12 | `prev 10` | unchanged navigation | Ok (no) | = today | - |
| 13 | `next 10` | unchanged navigation | Ok (no) | = today | - |
| 14 | `nudge-` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 15 | `nudge+` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 16 | `[` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 17 | `]` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 18 | `mark in` | unchanged marks | Ok (yes) | = today | - |
| 19 | `mark out` | unchanged marks | Ok (yes) | = today | - |
| 20 | `mark clear` | unchanged marks | Ok (no) | = today | - |
| 21 | `slip-` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 22 | `slip+` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 23 | `slide-` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 24 | `slide+` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 25 | `slip-10` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 26 | `slip+10` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 27 | `slide-10` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 28 | `slide+10` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 29 | `mark` | unchanged marks | Ok (yes) | = today | - |
| 30 | `roll-` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 31 | `roll+` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 32 | `copy` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 33 | `cut` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 34 | `paste` | unchanged source | Err(NoClip) (no) | = today | - |
| 35 | `paste-insert` | unchanged source | Err(NoClip) (no) | = today | - |
| 36 | `track-up` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 37 | `track-down` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 38 | `cut-` | unchanged navigation | Ok (no) | = today | - |
| 39 | `cut+` | unchanged navigation | Ok (no) | = today | - |
| 40 | `marker-` | unchanged navigation | Ok (no) | = today | - |
| 41 | `marker+` | unchanged navigation | Ok (no) | = today | - |
| 42 | `insert` | unchanged source | Err(NoClip) (no) | = today | - |
| 43 | `overwrite` | unchanged source | Err(NoClip) (no) | = today | - |
| 44 | `insert-marked` | unchanged marks | Err(NoMarks(Both)) (no) | = today | - |
| 45 | `overwrite-marked` | unchanged marks | Err(NoMarks(Both)) (no) | = today | - |
| 46 | `xfade` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 47 | `xfade-curve` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 48 | `gain-` | 3 audio | Err(NoClip) (no) | Ok (yes) | A1 clip 1 |
| 49 | `gain+` | 3 audio | Err(NoClip) (no) | Ok (yes) | A1 clip 1 |
| 50 | `track-gain-` | track audio | Err(NoTrack) (no) | Ok (yes) | A1 clip 1 |
| 51 | `track-gain+` | track audio | Err(NoTrack) (no) | Ok (yes) | A1 clip 1 |
| 52 | `mute` | track either | Err(NoTrack) (no) | Ok (yes) | V1 clip 1 |
| 53 | `solo` | track either | Err(NoTrack) (no) | Ok (yes) | V1 clip 1 |
| 54 | `bright-` | 3 video | Err(NoClip) (no) | Ok (yes) | V1 clip 1 |
| 55 | `bright+` | 3 video | Err(NoClip) (no) | Ok (yes) | V1 clip 1 |
| 56 | `contrast-` | 3 video | Err(NoClip) (no) | Ok (yes) | V1 clip 1 |
| 57 | `contrast+` | 3 video | Err(NoClip) (no) | Ok (yes) | V1 clip 1 |
| 58 | `sat-` | 3 video | Err(NoClip) (no) | Ok (yes) | V1 clip 1 |
| 59 | `sat+` | 3 video | Err(NoClip) (no) | Ok (yes) | V1 clip 1 |
| 60 | `opacity-` | 3 video | Err(NoClip) (no) | Ok (yes) | V1 clip 1 |
| 61 | `opacity+` | 3 video | Err(NoClip) (no) | Ok (no) | V1 clip 1 |
| 62 | `clip-off` | 3 either | Err(NoClip) (no) | Ok (yes) | V1 clip 1 |
| 63 | `select-fwd` | unchanged select | Ok (no) | = today | - |
| 64 | `select-back` | unchanged select | Err(Select) (no) | = today | - |
| 65 | `select-track` | unchanged select | Err(NoClip) (no) | = today | - |
| 66 | `select-invert` | unchanged select | Ok (no) | = today | - |
| 67 | `select-under` | unchanged select | Ok (no) | = today | - |
| 68 | `select-same` | unchanged select | Err(NoClip) (no) | = today | - |
| 69 | `pan-` | 3 audio | Err(NoClip) (no) | Ok (yes) | A1 clip 1 |
| 70 | `pan` | 3 audio | Err(NoClip) (no) | Ok (no) | A1 clip 1 |
| 71 | `pan+` | 3 audio | Err(NoClip) (no) | Ok (yes) | A1 clip 1 |
| 72 | `unmark all` | unchanged markers | Err(Marker) (no) | = today | - |
| 73 | `crop-l+` | 3 video | Err(NoClip) (no) | Ok (yes) | V1 clip 1 |
| 74 | `crop-l-` | 3 video | Err(NoClip) (no) | Ok (no) | V1 clip 1 |
| 75 | `crop-t+` | 3 video | Err(NoClip) (no) | Ok (yes) | V1 clip 1 |
| 76 | `crop-t-` | 3 video | Err(NoClip) (no) | Ok (no) | V1 clip 1 |
| 77 | `crop-r+` | 3 video | Err(NoClip) (no) | Ok (yes) | V1 clip 1 |
| 78 | `crop-r-` | 3 video | Err(NoClip) (no) | Ok (no) | V1 clip 1 |
| 79 | `crop-b+` | 3 video | Err(NoClip) (no) | Ok (yes) | V1 clip 1 |
| 80 | `crop-b-` | 3 video | Err(NoClip) (no) | Ok (no) | V1 clip 1 |
| 81 | `link-av` | unchanged whole-timeline | Ok (yes) | = today | - |
| 82 | `unlink` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 83 | `link` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 84 | `unlink-all` | unchanged whole-timeline | Ok (no) | = today | - |
| 85 | `pip key` | 3 video | Err(NoClip) (no) | Ok (yes) | V1 clip 1 |
| 86 | `pip unkey` | 3 video | Err(NoClip) (no) | Err(XKey) (no) | V1 clip 1 |
| 87 | `source` | unchanged source | Err(NoClip) (no) | = today | - |
| 88 | `unload` | unchanged source | Ok (no) | = today | - |
| 89 | `src-prev` | unchanged source | Err(NoSource) (no) | = today | - |
| 90 | `src-next` | unchanged source | Err(NoSource) (no) | = today | - |
| 91 | `src-in` | unchanged source | Err(NoSource) (no) | = today | - |
| 92 | `src-out` | unchanged source | Err(NoSource) (no) | = today | - |
| 93 | `match` | unchanged source | Ok (no) | = today | - |
| 94 | `match-back` | unchanged source | Err(NoSource) (no) | = today | - |
| 95 | `dur-` | OPEN | Err(Transition) (no) | = today | - |
| 96 | `dur+` | OPEN | Err(Transition) (no) | = today | - |
| 97 | `env` | 3 audio | Err(NoClip) (no) | Ok (yes) | A1 clip 1 |
| 98 | `env-del` | 3 audio | Err(NoClip) (no) | Err(Gain) (no) | A1 clip 1 |
| 99 | `env-` | 3 audio | Err(NoClip) (no) | Ok (yes) | A1 clip 1 |
| 100 | `env+` | 3 audio | Err(NoClip) (no) | Ok (yes) | A1 clip 1 |
| 101 | `reverse` | 3 either | Err(NoClip) (no) | Ok (yes) | V1 clip 1 |
| 102 | `opacity-key` | 3 video | Err(NoClip) (no) | Ok (yes) | V1 clip 1 |
| 103 | `opacity-unkey` | 3 video | Err(NoClip) (no) | Err(OpacityKey) (no) | V1 clip 1 |
| 104 | `point prev` | 3 either | Err(NoClip) (no) | Err(NoPoint) (no) | V1 clip 1 |
| 105 | `point next` | 3 either | Err(NoClip) (no) | Err(NoPoint) (no) | V1 clip 1 |
| 106 | `target` | unchanged view | Ok (no) | = today | - |
| 107 | `pan-key` | 3 audio | Err(NoClip) (no) | Ok (yes) | A1 clip 1 |
| 108 | `pan-unkey` | 3 audio | Err(NoClip) (no) | Err(PanKey) (no) | A1 clip 1 |
| 109 | `track-lock` | track either | Err(NoTrack) (no) | Ok (yes) | V1 clip 1 |
| 110 | `split-all` | 1 all-tracks | Ok (yes) | Ok (yes) | - |
| 111 | `label` | 3 either | Err(NoClip) (no) | Ok (yes) | V1 clip 1 |
| 112 | `top` | 1 top | Ok (yes) | Ok (yes) | V1 clip 1, A1 clip 1 |
| 113 | `tail` | 1 tail | Ok (yes) | Ok (yes) | V1 clip 1, A1 clip 1 |
| 114 | `top-ripple` | 1 top-ripple | Ok (yes) | Ok (yes) | V1 clip 1, A1 clip 1 |
| 115 | `tail-ripple` | 1 tail-ripple | Ok (yes) | Ok (yes) | V1 clip 1, A1 clip 1 |
| 116 | `extend-in` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 117 | `extend-out` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 118 | `dup` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 119 | `dup-ripple` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 120 | `split-marks` | unchanged marks | Err(NoMarks(Both)) (no) | = today | - |
| 121 | `swap-prev` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 122 | `swap-next` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 123 | `fade-both` | 3 audio | Err(NoClip) (no) | Ok (no) | A1 clip 1 |
| 124 | `extend-in-ripple` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 125 | `extend-out-ripple` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 126 | `reverse-order` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 127 | `select-marks` | unchanged select | Err(NoMarks(Both)) (no) | = today | - |
| 128 | `snapshot` | unchanged whole-timeline | Ok (no) | = today | - |
| 129 | `snapshot-restore` | unchanged whole-timeline | Err(Snapshot) (no) | = today | - |
| 130 | `trim-marks` | unchanged marks | Err(NoMarks(Both)) (no) | = today | - |
| 131 | `crop-marks` | unchanged marks | Err(NoMarks(Both)) (no) | = today | - |
| 132 | `lift-marks` | unchanged marks | Err(NoMarks(Both)) (no) | = today | - |
| 133 | `extract-marks` | unchanged marks | Err(NoMarks(Both)) (no) | = today | - |
| 134 | `replace` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 135 | `heal` | unchanged whole-timeline | Err(Heal) (no) | = today | - |
| 136 | `swap-prev sync` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 137 | `swap-next sync` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 138 | `gap-next` | unchanged navigation | Err(Gap) (no) | = today | - |
| 139 | `gap-prev` | unchanged navigation | Ok (no) | = today | - |
| 140 | `gap-close` | unchanged whole-timeline | Ok (yes) | = today | - |
| 141 | `transition-next` | unchanged navigation | Err(NoTransition) (no) | = today | - |
| 142 | `transition-prev` | unchanged navigation | Err(NoTransition) (no) | = today | - |
| 143 | `transition-first` | unchanged navigation | Err(NoTransition) (no) | = today | - |
| 144 | `transition-last` | unchanged navigation | Err(NoTransition) (no) | = today | - |
| 145 | `clips-up` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 146 | `clips-down` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 147 | `marker-left` | unchanged markers | Err(Marker) (no) | = today | - |
| 148 | `marker-right` | unchanged markers | Err(Marker) (no) | = today | - |
| 149 | `align-start` | 2 | Err(Align) (no) | Err(Align) (no) | - |
| 150 | `align-end` | 2 | Err(Align) (no) | Err(Align) (no) | - |
| 151 | `align-here` | 2 | Err(AlignNone) (no) | Err(AlignNone) (no) | - |
| 152 | `align-end-here` | 2 | Err(AlignNone) (no) | Err(AlignNone) (no) | - |
| 153 | `purge-unused` | unchanged whole-timeline | Err(NothingUnused) (no) | = today | - |
| 154 | `in-` | unchanged marks | Err(MarkUnset) (no) | = today | - |
| 155 | `in+` | unchanged marks | Err(MarkUnset) (no) | = today | - |
| 156 | `out-` | unchanged marks | Err(MarkUnset) (no) | = today | - |
| 157 | `out+` | unchanged marks | Err(MarkUnset) (no) | = today | - |
| 158 | `marks-here` | unchanged marks | Err(MarkUnset) (no) | = today | - |
| 159 | `marks-all` | unchanged marks | Ok (yes) | = today | - |
| 160 | `goto-edit` | unchanged navigation | Err(NoUndo) (no) | = today | - |
| 161 | `goto-redo` | unchanged navigation | Err(NoRedo) (no) | = today | - |
| 162 | `clip-center` | 2 | Err(Center) (no) | Err(Center) (no) | - |
| 163 | `mark-selection` | unchanged marks | Err(NoClip) (no) | = today | - |
| 164 | `mark-clip` | unchanged marks | Ok (yes) | = today | - |
| 165 | `mark-track` | unchanged marks | Ok (yes) | = today | - |
| 166 | `select-linked` | unchanged select | Err(NoClip) (no) | = today | - |
| 167 | `alone` | unchanged select | Err(NoClip) (no) | = today | - |
| 168 | `undo-all` | unchanged undo | Ok (no) | = today | - |
| 169 | `redo-all` | unchanged undo | Ok (no) | = today | - |
| 170 | `marker-first` | unchanged navigation | Ok (no) | = today | - |
| 171 | `marker-last` | unchanged navigation | Ok (no) | = today | - |
| 172 | `copy-here` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 173 | `attrs-copy` | 2 | Err(Attrs) (no) | Err(Attrs) (no) | - |
| 174 | `attrs-paste` | 2 | Err(Attrs) (no) | Err(Attrs) (no) | - |
| 175 | `mark-markers` | unchanged marks | Err(Marker) (no) | = today | - |
| 176 | `gap-close-all` | unchanged whole-timeline | Ok (yes) | = today | - |
| 177 | `gap-close-tracks` | unchanged whole-timeline | Ok (yes) | = today | - |
| 178 | `gap-close-sync` | unchanged whole-timeline | Ok (yes) | = today | - |
| 179 | `fill-gap` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 180 | `fill-gap-before` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 181 | `butt` | 2 | Err(AlignNone) (no) | Err(AlignNone) (no) | - |
| 182 | `track-dup` | 2 | Err(TrackDup) (no) | Err(TrackDup) (no) | - |
| 183 | `goto-in` | unchanged navigation | Err(MarkUnset) (no) | = today | - |
| 184 | `goto-out` | unchanged navigation | Err(MarkUnset) (no) | = today | - |
| 185 | `clip-center-marks` | unchanged marks | Err(CenterMarks) (no) | = today | - |
| 186 | `marker-clips` | unchanged markers | Ok (yes) | = today | - |
| 187 | `marker-selection` | unchanged markers | Err(NoClip) (no) | = today | - |
| 188 | `split` | 1 split | Err(NoClip) (no) | Ok (yes) | V1, A1 (every unlocked track the playhead cuts) |
| 189 | `{` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 190 | `}` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 191 | `zoom0` | unchanged view | Ok (no) | = today | - |
| 192 | `size` | 3 video | Err(NoClip) (no) | Ok (yes) | V1 clip 1 |
| 193 | `unmark` | unchanged markers | Err(Marker) (no) | = today | - |
| 194 | `gap` | 2 | Err(NoClip) (no) | Err(NoClip) (no), note: select-a-clip text | - |
| 195 | `close-gaps sync` | unchanged whole-timeline | Ok (yes) | = today | - |
| 196 | `track+ video` | unchanged whole-timeline | Ok (yes) | = today | - |
| 197 | `track-` | 2 | Err(NoTrack) (no) | Err(NoTrack) (no) | - |
| 198 | `freeze` | unchanged whole-timeline | Ok (yes) | = today | - |

## 1. The rule (the seat's reading of R136, stated once; what the established editors do, CITED FROM MEMORY, NO NETWORK: these are my recollections of the vendors' manuals, unverified)

Recalled: Premiere Pro: Add Edit (Cmd/Ctrl+K) cuts at the playhead on the TARGETED tracks, Add Edit to All Tracks
(Shift+Cmd/Ctrl+K) on every track; Ripple Trim Previous / Next Edit to Playhead (Q / W) and Trim Previous / Next Edit to
Playhead (Opt/Alt+Q / W) act on targeted tracks; "Selection Follows Playhead" (an opt-in Sequence mode) SELECTS the clips
under the playhead on targeted tracks. DaVinci Resolve: Split Clip / razor (Cmd/Ctrl+B) and Trim Start / Trim End to the
playhead (Shift+[ / Shift+]) act on the tracks whose Auto Track Selector is on when nothing is selected, else on the
selected clips; with nothing selected the Inspector shows the clip under the playhead on the highest auto-selected track
(least certain of these). Final Cut Pro: Blade (Cmd+B) cuts the primary-storyline clip under the skimmer or playhead,
Blade All (Shift+Cmd+B) every lane; adjustments with nothing selected (volume up / down, Enable / Disable "V", the
Inspector) act on the clip under the playhead and do NOT select it. Avid Media Composer: Add Edit cuts on the enabled
(active) tracks at the position indicator. Track mute / solo: a track-header toggle in Premiere, Resolve and Avid; I recall
no default keyboard mute that acts without a track named; FCP is trackless.

### 1.1 What the editor already has (measured at 3644fd3ee)
- `EditorState.target: Option<usize>` (editor.rs:54): the insert words' target track, session state (not undo, not EDL),
  set by `target` / `target V2` / `target off` (`target_verb` :3681, `set_target` :3666), painted on both faces
  (STRIATARGETPAINT), stepped by the kernel's `A` (STRIAKTARGET). `aim(track)` (:3655) is its one rule for the insert
  roads: "a target of another kind than the road's own track is `EditError::Kind`".
- `Track.locked`: `split_all` (:7048) skips a locked track; `razor_locked_err` (:14971) turns "nothing left but locked
  tracks" into `Locked`; every commit refuses a change to a locked track (`lock_guard`, `EditError::Locked`).
- `split-all` (:7048): every unlocked track whose clip the playhead falls strictly inside (`Timeline::spanning` :6339),
  ONE commit (`split_tracks` :7060), the right halves selected.
- `top` / `tail` / `-ripple` (`top_tail` :7540): with an EMPTY set they already pick every track's clip under the playhead
  (locked ones included: a locked track then refuses the whole word `Locked` at the commit).
- `select-under` (:8005-8018): `c.covers(ph)` on every track.
- The schedule's ONE winner `schedule::top(tl, kind, t)` (schedule.rs:127): the highest-numbered ACTIVE track of the kind
  (mute / solo) whose clip at t is not switched off. The gap words (STRIAGAPWORDS :9333) already use "the primary selected
  clip's track, else the top video track (the highest-index one, the schedule's `top` rule)"; `match` uses "the selected
  clip when it covers the playhead, else the schedule's ONE winner there". The kernel's own re-targeting (section 6) is
  `schedule::top` for video and audio, plus an off-clip fallback for `clip-off`.

### 1.2 Kind 1 — cut at the playhead on the TARGET TRACKS (the ONE place: `EditorState::cut_tracks`)
With nothing selected a kind-1 word acts at the playhead on the target tracks, which are: the `target` track when one is
set (locked -> `Locked`; no clip strictly under the playhead there -> `NoClip`); else EVERY unlocked track with a clip
strictly under the playhead (split-all's own set; none but locked ones -> `Locked`, none at all -> `NoClip`). The forms:
`split` -> `split_tracks(&cut_tracks)` (the ONE commit split-all uses); `top` / `tail` / `top-ripple` / `tail-ripple` ->
`top_tail` whose empty-set branch reads `cut_tracks` instead of "every track" (CHANGE: with nothing selected they now
honour `target` and skip locked tracks, as split-all does; today a locked track under the playhead refuses them whole);
`mark-in` / `mark-out` (trim the selected clip's edge to the playhead) -> the `top` / `tail` form. `split-all` keeps its
name's meaning (all unlocked tracks, target ignored: Premiere's "to All Tracks"). The selection is left as it was
(nothing): `split_tracks` selects the right halves, so the word restores "nothing selected" (Premiere's Add Edit and FCP's
Blade do not select).

### 1.3 Kind 3 — the clip under the playhead (the ONE resolver: `EditorState::acting_clip(aim)`)
With a selection the resolver returns it (the arm runs exactly as today). With nothing selected: the target tracks are
`[target]` when set (a word whose aim is the other kind refuses `EditError::Kind`, `aim()`'s rule; an `either` word takes
the target whatever its kind), else every track. On them: **the clip the schedule shows (video) or plays (audio) at the
playhead, `schedule::top`'s order: the highest-numbered active track whose clip there is on; when none is shown or heard
there, the highest-numbered target track's clip under the playhead anyway (a switched-off clip, or one on a muted track)**.
Aim per word in the table: video words take video tracks, audio words audio tracks, `either` words the video rule, then
the audio rule. Locked tracks are not skipped: an edit on the clip the person sees on a locked track refuses `Locked`
(the commit's own guard), it never jumps to a hidden clip below. No clip -> `NoClip` as today. The word acts on that ONE
clip as a click would select it (`EditorState::select`, the click's rule: a linked clip brings its mates, as a click
does), then the selection goes back to nothing (FCP does not select; Premiere's opt-in mode does; the brief names FCP's).
With no target set, pass one IS `schedule::top` (the kernel's `shown_clip` / `edit_target` / `edit_pan_target`), pass two
IS the kernel's `off_clip` generalised to every kind-3 word.

### 1.4 Track words (the fourth question) — PROPOSAL T2, the seat decides
Today `mute` / `solo` / `track-gain-` / `track-gain+` / `track-lock` act on the selected clip's track and refuse `NoTrack`
with nothing selected; the kernel acts on the shown clip's track (`flag_target` for mute / solo, `edit_target` for
track-gain). Proposal T2 (build this unless the seat says T1): with nothing selected a track word acts on the `target`
track when set, else on the track of **the highest-numbered track holding a clip under the playhead, muted or not**
(`mute` / `solo` / `track-lock` video first then audio; `track-gain` audio), through the same resolver (pass two only, so a
second press of `mute` reaches the track the first press muted: a toggle). Why not pass one: a muted track is not
"active", so `mute` twice would mute a second track. Alternative T1: the `target` track only, else `NoTrack` as today
(simpler; loses the kernel's present mute-by-key on the shown track). Measured difference from the kernel's `flag_target`:
with V2 shown and V1 already muted, `flag_target` unmutes V1 (the highest MUTED track), T2 mutes V2.

### 1.5 Kind 2 — needs a selection (unchanged behaviour, now by rule, tested as a kind)
Every kind-2 word refuses with nothing selected exactly as today (measured: none acts). The table test proves it per word.
The note: today's text is `<word>: no such clip` (`editor::refusal_note` :6461 = `<word>: <EditError>`; NoClip's text
"no such clip", lib.rs:545), which does not say "select a clip", so it changes (the brief's NOTES clause), ONE text in
face::notes: **`<word>: no such clip; select the clip it acts on`**, composed by `refusal_note` when the word is kind 2
and the error is `NoClip`. Why this wording: `refusal_note` has no state (both faces call `refusal_note(verb, &e)`), and
seven kind-2 words also refuse `NoClip` WITH a selection for another reason (measured: roll-, roll+, extend-in,
extend-out, extend-in-ripple, extend-out-ripple, link); "select the clip it acts on" is true in both states, "select a
clip first" would mislead them. Kind-2 words with their own refusal keep it (they already say what is needed: align*,
butt `AlignNone`, `track-dup`, `clip-center`, `attrs-*`; `track-` keeps "no such track"). The host's `xfade` keeps its
own better text (`EditorState::xfade_refusal`, editor.rs:2765, read first by the host at nle_face.rs:314). Reach: the
kernel band (every refusal through `refusal_note`, vplay.rs:5019) and the host's `refusal_note` sites; the host arms that
format `"{v}: {e}"` themselves (measured example: `nudge-` / `nudge+` -> "nudge: no such clip", nle_face.rs:3581) keep
the old text: listed exactly in the hand-back after the build (host measurement re-run), owed NOSEL-HOSTREFUSAL (onto
`refusal_note`), or granted now as G2.

### 1.6 Undo, history, notes
- A playhead-clip edit is the arm's ONE commit: one undo step, redo restores it; undo / redo leave nothing selected.
- The history entry names the clip the same way as the note: `arm_word` (editor.rs:2152, which the host also calls first,
  nle_face.rs:5049) appends ` (<V1 clip 1>)` to the armed word when nothing is selected and the word is kind 3 or track
  (the existing set-word shape is `<word> (<n> clips)`, `counted_word` :5271). Kind-1 words keep their plain name.
- The clip phrase is ONE fn in face::notes, `clip_words(tl, (t, i)) -> "V1 clip 1"` (the existing phrase of
  `link_split_text`, face/notes.rs: "`<track> clip <n>`").
- `EditorState::acting() -> Option<Clip>` (new accessor): the selected clip, else the clip the last nothing-selected word
  acted on (`acted`, session state like `target`, reset by every `verb`); the core's own note readers that take the
  selected clip (`pan_note` :6655, `laid_line` :5726) read `acting()`, so the kernel's pan note and every core note name
  the acted clip. The HOST's own success lines read `self.state.selected()` after the word (measured: nle_face.rs:3216
  gain / fade line, :4771 opacity, :9401 placement, :9923 env, :10256 env-curve): with nothing selected again after the
  word they would show NO success line (never a wrong one). G1 below asks to switch those five reads to `acting()` and
  to append `face::notes::acted_tail(&state)` (` on V1 clip 1`, empty with a selection) to the host's note in
  `Face::verb` (one line, nle_face.rs:5051) and on the key road's `Route::Editor` arm (one line, :575). Without G1 the
  host names the clip only in the history list: owed NOSEL-HOSTNOTE.

## 2. The mechanism (what I extend, by name; what I do not duplicate)
- Extended: `EditorState::verb` (editor.rs:2145), the ONE dispatch. It becomes: arm the word (as today), then
  `self.nosel(v)` instead of `self.verb_unnamed(v)`. `nosel` is a no-op with a selection (returns `verb_unnamed(v)`), and
  with nothing selected reads the word's kind from the table and: kind 1 -> the form over `cut_tracks()`; kind 3 / track ->
  `acting_clip(aim)`, `select(t, i)` (the click's rule), `acted = Some((t, i))`, `verb_unnamed(v)`, `deselect()`; every
  other kind -> `verb_unnamed(v)` unchanged. ONE call site for the rule; ZERO arm edits for kinds 2 / 3 / track (the arms
  read the selection in 355 places across 125 verb fns, measured on editor.rs's non-test lines: 61 `self.selected()`,
  139 `self.selection`, 155 `self.set`; lending the resolved clip at the dispatch gives every arm its clip, and with a
  selection the arms run byte-identical code). This is a deliberate reading of the brief's "every kind-3 arm calls [the
  resolver] instead of reading `selection`": the resolver is called ONCE, for every kind-3 arm, at the dispatch they all
  pass through; editing 125 arms would be 125 chances of drift. If the seat wants the per-arm form, that is a FAIL and I
  redesign.
- Kind 1's only arm edit: `top_tail`'s empty-set branch (:7543-7551, "every clip of every track") reads `cut_tracks()`.
- Not duplicated: `split_tracks` (split-all's commit), `top_tail` (the trim walk), `select` (the click's mate rule),
  `schedule::top`'s predicate (pass one calls `Timeline::active_tracks` and `Clip::off` exactly as schedule.rs:128 does;
  if `schedule::top` can take a track filter without a second copy I call it; else a `top_in(tl, kind, t, tracks)` in
  schedule.rs that `top` itself becomes a call of, so ONE predicate), `aim`'s kind rule, `razor_locked_err`, `commit`,
  `arm_word`, `refusal_note`, `xfade_refusal`.
- Data: `acted: Option<(usize, usize)>` (session field, never undo, never EDL, never dirty), retracked like `target` by
  the track maps (editor.rs:1547) or simply reset by the next `verb` (it is read only right after the word). No lock: core
  state owned by the face that owns the `EditorState`.

## 3. The table: a const in the core
`pub enum NoSel { Cut(CutForm), Need, Attr(Aim), Track(Aim), Same(Why) }`, `pub enum CutForm { Split, Top, Tail, TopRipple,
TailRipple, AllTracks }`, `pub enum Aim { Video, Audio, Either }`, `pub enum Why { Navigation, View, Undo, Marks, Markers,
Select, Source, WholeTimeline, Open }`, `pub const NOSEL: &[(&str, NoSel)]` (198 rows, word -> kind, in editor.rs as a named
tail block), `pub fn nosel_kind(word) -> Option<NoSel>` (the exact word, else its first token, else the table word whose
`trim_end_matches(['-','+'])` it is: the host passes `nudge` for `nudge-` to `refusal_note`, nle_face.rs:582). Why not on
keys.rs ROWS: a ROWS row is one BINDING (key, modifiers, faces); a word has several bindings (`prev` on Left and comma,
the undo chords), so a per-row kind would be written once per binding and could disagree; a word -> kind table is written
once and the coverage test ties it to ROWS (keys.rs not touched). Help / usage may read `nosel_kind` (pub); wiring a help
column is not in this arc.

## 4. Files and the shape of each change
1. `unaos/libs/media/timeline_core/src/editor.rs`: `verb` calls `nosel` (one line); a named tail block STRIANOSEL
   (SR1338) with `NoSel` / `CutForm` / `Aim` / `Why`, `NOSEL`, `nosel_kind`, `cut_tracks`, `acting_clip`, `nosel`,
   `acting`; `acted` field + its `new` initialiser; `top_tail`'s empty-set branch -> `cut_tracks`; `arm_word` appends the
   clip phrase (one line, the body in the tail block); `refusal_note` -> the kind-2 text (body in face::notes); `pan_note`
   and `laid_line` read `acting()`; the two in-file tests whose expectation moves (section 7). Estimated +450 lines (the
   198-row table is most of it), no new file (editor.rs grows by named tail blocks by convention).
2. `unaos/libs/media/timeline_core/src/face/notes.rs`: `clip_words`, `acted_tail`, `SELECT_THE_CLIP` const +
   `needs_selection_note(word)`; their KATs.
3. `unaos/libs/media/timeline_core/src/schedule.rs` ONLY IF `top` needs the track filter (one predicate, `top` calls it;
   NOT in the brief's list: I ask the grant here; without it `acting_clip` reads `Timeline::active_tracks` /
   `Clip::off` directly, the same two facts, no copy of a fn).
4. `unaos/libs/media/timeline_core/tests/nosel.rs` (new integration test, under 1,500 lines): the table test and the kind
   tests (section 5). Not under face/: it tests editor behaviour, and an integration test reads only the pub API both
   faces read.
5. `handlers/stria/tests/*.rs`: ONLY the expectations that move (section 7), each listed before / after in the commit.
6. `unaos/scripts/oneface.registry`: `stria | distinct | acting_clip cut_tracks nosel_kind NOSEL  # census: 0` (measured:
   0 kernel declarations of each at 3644fd3ee); the plant proved on a scratch copy of the tree (a kernel file declaring
   `fn acting_clip` -> `oneface|...|acting_clip` NEW), `new=0` on the tree after. (NOT in the brief's list but named by its
   ONEFACE clause; I read that as the grant.)
7. `docs/dev/RULINGS.md` (R136 row, R135's shape), `docs/dev/LEDGER.md` (SR1338 row at the table's end, 7 cells),
   `docs/dev/evidence/wave36-seat/strianosel/` (design.md, the table before / after, suites, gates, ledger-check,
   no_std, go-reds, host measurement).
8. G1 / G2 (only if granted): `handlers/stria/src/nle_face.rs` five `selected()` -> `acting()` reads, two `acted_tail`
   lines; and the host kind-2 arms that format `"{v}: {e}"` onto `refusal_note` (exact lines after the build).
NOT touched: any kernel file, user-stria, stria-view, keys.rs, docs/dev/exec-branches.txt, the blueprint sheets.

## 5. Tests (tests/nosel.rs unless noted)
- THE TABLE TEST: every row of section 0 as data (word, kind, the fixture, expected result, timeline changed or not,
  expected acted clip / tracks, expected note for a refusal and the history word for an edit), run through
  `EditorState::verb`.
- COVERAGE: every `Answer::Editor` word of `keys::ROWS` has exactly one `NOSEL` row, and every `NOSEL` word is such a word
  (a new key word without a kind fails: the drift gate).
- PER KIND, each with nothing selected / with a selection (byte-equal to today: the timeline after the word with V1 clip 1
  selected equals the arm run on a state where the resolver is not consulted) / with no clip under the playhead (`NoClip`)
  / with a locked target track (`Locked`) / with two clips stacked under the playhead (V1 and V2 both: the video word acts
  on V2; V2 switched off: on V1; V2's track muted: on V1; only V2's off clip there: on V2; an audio word with A1 and A2:
  A2) / with `target` set (kind 1 cuts only the target; kind 3 takes the target's clip; a video word with an audio target
  refuses `Kind`).
- SELECTION: after a kind-3 / track / kind-1 word with nothing selected, `selection == None` and `set` is empty.
- UNDO: a playhead-clip edit is one undo step; undo restores the timeline; redo re-applies; `history_line` names
  `gain step -1.0 dB (A1 clip 1)`.
- THROUGH THE FACE: `face::route::dispatch` with `Input::Key(KeyIn::Host{..})` for one bound word of each kind (kind 1
  `split`, kind 2 `delete`, kind 3 `opacity-`, track `mute`), the Band row answering through `face::word` -> `face::route`
  -> `EditorState::verb` as both faces do, so the key table reaches the rule.
- NOTES: `needs_selection_note`, `clip_words`, `acted_tail` KATs; `refusal_note` kind-2 / kind-1 / kind-3 texts.
- GO-RED (each run, red, restored byte-identical, logged in evidence): (1) `acting_clip` returns the selection only
  (`Err(NoClip)` when none) -> the kind-3 table rows red; (2) `cut_tracks` ignores `target` -> the kind-1 target test red;
  (3) `delete` classified `Attr(Video)` in NOSEL -> the kind-2 rows red (delete acts with nothing selected); (4) one ROWS
  word's NOSEL row removed -> the coverage test red; (5) no_std: a `use std::` line in editor.rs -> `cargo build -p
  timeline_core --no-default-features` red.

## 6. THE KERNEL RE-TARGETING TABLE (vplay.rs READ-ONLY at 3644fd3ee; for the bench to delete after this arc)
| kernel fn | what it does today | the core call that replaces it |
|---|---|---|
| the pre-select block in `edit_key` (:2058-2061) | before every word but the playhead / view / tool roads and undo / redo, selects a clip at the playhead (the fns below), else `gap_select` | delete it: call `EditorState::verb(word)` with the selection as the person left it; `nosel` resolves kinds 1 / 3 / track and refuses kind 2. BEHAVIOUR CHANGE on UnaOS: kind-2 words (delete, nudge, slip, dup...) stop acting on the shown clip with nothing selected (R136: they need a selection; the band's click selects) |
| `shown_clip` (:2914) | `schedule::top(Video, at)`: the clip every other word acts on | `acting_clip(Aim::Video / Either)` pass one (identical with no target). Its OTHER use, `present_policy` (the presented frame's size policy), is not an edit target and stays |
| `edit_target` (:3291) | gain step words -> `schedule::top(Audio, at)`, else `shown_clip` | kind 3 audio (`gain-`/`gain+`) and track audio (`track-gain-`/`+`) through `acting_clip` |
| `edit_pan_target` (:5270) | pan words -> `schedule::top(Audio, at)` | kind 3 audio (`pan-`, `pan`, `pan+`, `pan-key`, `pan-unkey`) |
| `flag_target` (:3268) | `mute` / `solo`: the highest video track with a clip at `at` that is muted / solo, else `shown_clip` | track kind (T2): the target, else the highest track with a clip under the playhead, muted or not. Differs where noted in 1.4 |
| `off_clip` (:5361) | `clip-off` with nothing shown: the highest switched-off video clip | `acting_clip` pass two, for every kind-3 word |
| `EditorState::gap_select` (editor.rs:5621, called vplay.rs:2060) | no clip at the playhead: deselect; `dur-` / `dur+` select the fade to black over the playhead | the deselect: nothing (a nothing-selected word resolves or refuses by itself). The dur half: OPEN (section 8 Q1); until then the bench keeps `gap_select` for `dur-` / `dur+` only |
| `edit_undo_word` (:3110) | undo / redo skip the pre-select (keep the selection) | nothing: with no pre-select there is nothing to skip; it goes with the pre-select |
| the `edit_*_note` family (vplay.rs, ONEFACE baseline step 3) | read `st.selection` after the word | read `EditorState::acting()` (else they print nothing after a playhead-clip edit once the pre-select is gone); the bench's ONENOTES step |

## 7. Changed expectations (estimate; the exact list with before / after goes in the commit body from the real run)
Grep at 3644fd3ee for refusal literals of the affected words: timeline_core editor.rs `striakbandrefusal_tests`
(`refusal_note("[", NoClip) == "[: no such clip"` -> the kind-2 text; the `["size", "delete"]` loop: `size` now acts on the
clip under the playhead, `delete`'s note is the kind-2 text); handlers/stria/tests/nle.rs: `size: no such clip` with a clip
under the playhead (:1093, :17447) -> the size cycles the playhead clip; the `split: no such clip` lines there are
hand-set literals (unaffected). Any further test that pinned a NoClip / NoTrack for a kind-1, kind-3 or track word with a
clip under the playhead, or the old kind-2 text, is listed from the run; no other expectation is edited.

## 8. OPEN (questions for the seat; I build the stated default unless told otherwise)
- Q1 `dur-` / `dur+` (transition words): the kernel, with no clip under the playhead, selects the fade to black there
  (`gap_select`); the host refuses `Transition` ("transition is not on a cut of a video track"). A fifth rule ("with
  nothing selected a transition word takes the transition or fade under the playhead") would be R136's reading for
  transitions. Default: unchanged in this arc (row OPEN), owed NOSEL-TRANSITION.
- Q2 track words: T2 (default) or T1 (section 1.4).
- Q3 the kind-2 text: `<word>: no such clip; select the clip it acts on` (default) vs the brief's literal "select a clip"
  (wrong for 7 words with a selection, section 1.5).
- Q4 grants: G1 (host success lines read `acting()` + one `acted_tail` line in `Face::verb` and one on the key road),
  G2 (host kind-2 arms that format their own refusal onto `refusal_note`), schedule.rs (one predicate for `top`), the
  oneface.registry row. Default without a grant: not built, owed (NOSEL-HOSTNOTE, NOSEL-HOSTREFUSAL), acting_clip reads
  the two facts directly.

## 9. Cargo, gates, the hand-back
CARGO (one at a time, free >= 6000 MB, CARGO_BUILD_JOBS=2, the warm target dir, timeout 3000): before any edit (now, at
the cut) and after: `cargo test -p timeline_core`; `cargo test -p stria --no-fail-fast`; `cargo test -p stria-view`;
`cargo test -p nle`; `cargo build -p timeline_core --no-default-features`. Known red at this cut, not mine:
`striaentryusage_bare_word_refused_with_usage` (container fonts). GATES before the commit: `./arroyo gates` from unaos/
(the `GATES:` line and every red row named; ONEFACE only down), `bash unaos/scripts/ledger-check.sh` RED count before and
after (my row adds no finding). ONE commit (or two if the seat prefers the notes apart), committer Claude, message by
`git commit -F` from a quoted heredoc, body = this design's summary + the ledger row + the MEASURE line + the changed
expectations before / after. Hand-back: sha / parent, `git show --stat`, each cargo command with rc and counts, the
GATES line, the final table (after = measured on the built tree, not emulated), the kernel table above, the blueprint
line (`blueprint: handlers kept=BP-handlers-2,BP-handlers-4,BP-handlers-14; shape kept=BP-shape-2,BP-shape-9 changed=none`),
refs made (exec-rmbp-strianosel only), owed (NOSEL-TRANSITION, NOSEL-HOSTNOTE / -HOSTREFUSAL unless granted, the
BP-handlers-14 clause). A typed word with an argument takes its first token's kind (`gain 3` -> `gain-`'s row by the
trim rule, `label red` -> `label`'s; `split-every 10` matches no row and is unchanged).
