# STRIAHOSTROADS commit C (SR1352, CANCEL-DECLINES): every changed expectation, before / after

Measured at 672feab4d before the edit: the host key road already DECLINES Escape with nothing live (`Face::key`'s
`Route::Cancel` arm returns `transport(Cancel)`, false when nothing ended), pinned by stria tests/nle.rs:1470
(`nlefaceexport_busy_then_esc_cancels_with_the_partial_files_named`: "Esc with nothing running takes nothing"), unchanged.
The one host expectation that moves (the seat's listed change, MEASURE condition 2):

| file:line | before | after |
|---|---|---|
| handlers/stria/tests/wordroad.rs:60 at this commit, :61 at the cut (`wordroad_typed_transport_and_entry_words_act`) | `assert_eq!(f.message_text(), before, "and says nothing new")` after a typed `cancel` with nothing live | `assert_eq!(f.notes.note.as_deref(), Some("cancel: nothing to cancel"), ..)` (the `before` binding dropped) |
| handlers/stria/tests/wordroad.rs:48 (doc line of the same test) | "`cancel` with nothing live does nothing and is still taken" | "... ends nothing, is still taken ... and notes `cancel: nothing to cancel`" |

Unchanged and still pinned: the typed `cancel` returns true (wordroad.rs:60); Escape with a running export is taken and stops
it, then declines (nle.rs:1462, :1470); every other Escape expectation of the host suite.
