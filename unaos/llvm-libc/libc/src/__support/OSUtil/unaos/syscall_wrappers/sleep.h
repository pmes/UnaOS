//===-- Wait for a time -----------------------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_SLEEP_H
#define LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_SLEEP_H

#include "hdr/errno_macros.h"
#include "hdr/time_macros.h"
#include "hdr/types/struct_timespec.h"
#include "src/__support/CPP/limits.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"
#include "src/__support/time/clock_gettime.h"
#include "src/__support/time/units.h"
#include <sys/syscall.h> // For syscall numbers

namespace LIBC_NAMESPACE_DECL {
namespace unaos_syscalls {

LIBC_INLINE ErrorOr<int> sleep(const timespec &req) {
  using namespace time_units;
  if (req.tv_sec < 0 || req.tv_nsec < 0 || req.tv_nsec >= 1_s_ns) {
    return Error(EINVAL);
  }

  // The clock decides whether it was long enough. Nothing interrupts a sleep.
  timespec now;
  auto result = internal::clock_gettime(CLOCK_MONOTONIC, &now);
  if (!result) {
    return Error(result.error());
  }
  timespec end = now;
  if (__builtin_add_overflow(end.tv_sec, req.tv_sec, &end.tv_sec))
    end.tv_sec = cpp::numeric_limits<time_t>::max() - 1;
  end.tv_nsec += req.tv_nsec;
  if (end.tv_nsec >= 1_s_ns) {
    end.tv_nsec -= 1_s_ns;
    ++end.tv_sec;
  }

  while (now.tv_sec < end.tv_sec ||
         (now.tv_sec == end.tv_sec && now.tv_nsec < end.tv_nsec)) {
    // At most a day at once.
    constexpr time_t SECONDS_MAX = 24 * 60 * 60;
    time_t seconds = end.tv_sec - now.tv_sec;
    if (seconds > SECONDS_MAX)
      seconds = SECONDS_MAX;
    const long nanoseconds = seconds * 1_s_ns + end.tv_nsec - now.tv_nsec;
    auto slept = syscall_checked<long>(SYS_SLEEP_MS,
                                       (nanoseconds + 1_ms_ns - 1) / 1_ms_ns);
    if (!slept)
      return Error(slept.error());

    result = internal::clock_gettime(CLOCK_MONOTONIC, &now);
    if (!result) {
      return Error(result.error());
    }
  }
  return 0;
}

} // namespace unaos_syscalls
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_SLEEP_H
