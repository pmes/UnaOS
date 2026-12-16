# STRIAUNITEDK (SR10259): the mutations, each red, each restored by copying the kept file back (cmp equal)

## M1 (/home/pmes/src/github.com/pmes/exec/scratch/striaunitedk/mut1.log)
thread 'face::perform::perform_tests::perform_release_every_arm' (1905575) panicked at unaos/libs/media/timeline_core/src/face/perform.rs:186:13:
  left: Plan { repaint: true, save: false, seek: Some(7), sound: None }
 right: Plan { repaint: true, save: true, seek: Some(7), sound: None }
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 796 filtered out; finished in 0.00s
error: test failed, to rerun pass `-p timeline_core --lib`

## M2 (/home/pmes/src/github.com/pmes/exec/scratch/striaunitedk/mut2.log)
thread 'face::perform::perform_tests::perform_release_every_arm' (1905933) panicked at unaos/libs/media/timeline_core/src/face/perform.rs:186:13:
  left: Plan { repaint: true, save: true, seek: None, sound: None }
 right: Plan { repaint: true, save: true, seek: Some(7), sound: None }
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 796 filtered out; finished in 0.00s
error: test failed, to rerun pass `-p timeline_core --lib`

## M3b (/home/pmes/src/github.com/pmes/exec/scratch/striaunitedk/mut3b.log)
error[E0004]: non-exhaustive patterns: `&drag::ReleaseArm::Toggled` not covered
error: could not compile `timeline_core` (lib test) due to 1 previous error; 4 warnings emitted

## M4 (/home/pmes/src/github.com/pmes/exec/scratch/striaunitedk/mut4.log)
thread 'face::perform::perform_tests::perform_ms_tick_is_out_ms_inverse' (1913423) panicked at unaos/libs/media/timeline_core/src/face/perform.rs:258:17:
  left: 0
 right: 1
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 796 filtered out; finished in 0.01s
error: test failed, to rerun pass `-p timeline_core --lib`

## M3 (kernel cargo check, the Toggled arm deleted from vplay.rs release_arm)
error[E0004]: non-exhaustive patterns: `&ReleaseArm::Toggled` not covered
    --> crates/kernel/src/video/vplay.rs:2524:38
     |
2524 |     let line: Option<String> = match &arm {
--

M1: perform.rs released() EnvDel save=false; M2: EnvDel seek=None; M3b: core released() Toggled arm deleted; M4: ms_tick as the old floor.
