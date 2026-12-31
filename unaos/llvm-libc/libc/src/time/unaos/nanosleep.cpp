//===-- UnaOS implementation of nanosleep ---------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/time/nanosleep.h"
#include "hdr/errno_macros.h"
#include "hdr/time_macros.h"
#include "src/__support/CPP/limits.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/__support/time/clock_gettime.h"
#include "src/__support/time/units.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, nanosleep,
                   (const timespec *req, [[maybe_unused]] timespec *rem)) {
  using namespace time_units;
  if (req->tv_sec < 0 || req->tv_nsec < 0 || req->tv_nsec >= 1_s_ns) {
    libc_errno = EINVAL;
    return -1;
  }

  // The clock decides whether it was long enough. Nothing interrupts a sleep,
  // so there is never a rest for |rem|.
  timespec now;
  auto result = internal::clock_gettime(CLOCK_MONOTONIC, &now);
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  timespec end = now;
  if (__builtin_add_overflow(end.tv_sec, req->tv_sec, &end.tv_sec))
    end.tv_sec = cpp::numeric_limits<time_t>::max() - 1;
  end.tv_nsec += req->tv_nsec;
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
    syscall_impl<long>(SYS_SLEEP_MS, (nanoseconds + 1_ms_ns - 1) / 1_ms_ns);

    result = internal::clock_gettime(CLOCK_MONOTONIC, &now);
    if (!result) {
      libc_errno = result.error();
      return -1;
    }
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
