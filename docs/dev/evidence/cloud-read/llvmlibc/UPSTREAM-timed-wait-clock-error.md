# For LLVM's C library, kept here: NOT SENT

Nothing is published until the owner says so. The change is in `unaos/llvm-libc/llvm-libc.patch`, in `src/__support/time/{clock_conversion,monotonicity}.h`,
`src/__support/threads/{CndVar,raw_mutex,raw_rwlock}.h`, `src/pthread/pthread_cond_utils.h` and `src/threads/linux/cnd_timedwait.cpp`. It names no system and stands alone.
Against LLVM 23.1.4 as the Rust project ships it; whether LLVM's main still has it is not known here.

**Title**: [libc] Do not ignore a clock's error when a timeout is converted to the monotonic clock

**Description**:

With `LIBC_COPT_TIMEOUT_ENSURE_MONOTONICITY`, a realtime timeout of a mutex, rwlock or condition variable goes through `ensure_monotonicity`, which calls `convert_clock`.
That function calls `internal::clock_gettime` for both clocks, drops both `ErrorOr<int>` results, and computes with the two `timespec`s. When a call fails, its `timespec` was never
written, so the new timeout is computed from uninitialized memory. The result is a timeout far in the future, or an invalid one, for which `ensure_monotonicity` reaches
`LIBC_ASSERT` and then `__builtin_unreachable()`.

`clock_gettime(CLOCK_REALTIME)` does not fail on a normal Linux. It does fail where the call is refused (a seccomp filter), and on a system that does not know the time of day yet and
says so.

After that, the wait loops know one error only. `RawMutex::lock_slow` and `RawRwLock::lock_slow` stop for `ETIMEDOUT` and go round for every other error, also when they have a timeout,
and a shared `CndVar` reports such a wait as a wakeup.

This change
- lets `convert_clock` and `ensure_monotonicity` return the error;
- lets `pthread_cond_timedwait`, `pthread_cond_clockwait` and the timed rwlock functions return `EAGAIN` then, before they have done anything, and `cnd_timedwait` `thrd_error`;
- ends a wait **that has a timeout** for every error but `EINTR`. A wait without a timeout goes on as before: its caller must not believe that it has the lock.

**To see it**: hold a rwlock for writing, call `pthread_rwlock_timedrdlock` from another thread with a deadline 20 ms ahead, on a system where `clock_gettime(CLOCK_REALTIME)` fails.
It does not return.

**Test**: none is added. The unit tests run on a Linux whose clock answers. A test would need a clock that can be made to fail.

## Open questions for them (not part of the description)

- `EAGAIN` is what the one system that we know of answers for an unset clock. For `pthread_rwlock_timedrdlock` POSIX uses it for "too many read locks". `EINVAL` would do too.

## Checked here (not part of the description)

A Python program on Linux that plays a kernel (not UnaOS) answered the time of day with `EAGAIN`. Before: the call above had not returned after 8 seconds and the program was ended. After: it returns 11 at
once, `pthread_cond_timedwait` too, and with a clock both return `ETIMEDOUT` as before. x86_64 only. LLVM's own unit tests for these files: NOT RUN.
