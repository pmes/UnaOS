# advmem2: draft, findings being tested (not final)
- fork in flight when a run ends: child not in the kill list, address space freed under it (mod.rs 634-693, cow.rs 137-160) READ
- clone in flight when its process is ended for memory: new thread is never asked to end (thread.rs 287-316, oom.rs) test pending
- fork+exit makes the parent's size shrink to nothing (space.rs shared_once_more) test pending
- a few MB, one page per 2 MiB, denies a native program every run larger than the reserve; test pending
- 4096 orphans of pid 1 stop fork for the run; test pending
