# For LLVM's C library, kept here: NOT SENT

Nothing is published until the owner says so. The change is in `unaos/llvm-libc/llvm-libc.patch`: `include/llvm-libc-macros/sys-select-macros.h` and a new
`test/src/sys/select/fd_set_test.cpp`. It names no system. Against LLVM 23.1.4 as the Rust project ships it; whether LLVM's main still has it is not known here.
Found by the builder of Rust's std for UnaOS, who saw `FD_CLR(1, &set)` clear descriptor 0 too.

**Title**: [libc] Fix FD_CLR and FD_ZERO

**Description**:

`__FD_MASK(fd)` has no parentheses around the whole, so `~__FD_MASK(fd)` in `FD_CLR` is `(~1UL) << bit`. That clears the descriptor and every lower one in the same word.
`FD_SET` and `FD_ISSET` are not affected.

`FD_ZERO` declares a loop counter `i`, so in `FD_ZERO(&sets[i])` the argument uses the macro's `i` and not the caller's. It now has a reserved name.

**Test**: `fd_set_test.cpp`, new: clear two of 130 descriptors and look at all of them; `FD_ZERO` with an argument that has an `i`.

## Checked here (not part of the description)

`unaos/llvm-libc/check/net.c` has the first case (set 0, 1 and 2, clear 1). LLVM's own unit tests, the new one too: NOT RUN.
