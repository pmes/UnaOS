//===-- Implementation of clock_gettime for UnaOS -------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/__support/time/clock_gettime.h"
#include "hdr/errno_macros.h"
#include "hdr/time_macros.h"
#include "src/__support/CPP/atomic.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"
#include "src/__support/time/units.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {
namespace internal {

using namespace time_units;

// Nanoseconds since the machine was started.
static ErrorOr<long> monotonic() {
  return unaos_syscalls::syscall_checked<long>(SYS_QUERY_NUM, UNAOS_NUM_CLOCK);
}

// The kernel knows the time of day in whole seconds. The monotonic clock counts
// between them, from the last second which was seen to begin.
static ErrorOr<long> realtime() {
  static cpp::Atomic<long> offset = 0;
  constexpr long SECOND = 1_s_ns;

  ErrorOr<long> seconds = unaos_syscalls::syscall_checked<long>(SYS_TIME);
  if (!seconds)
    return seconds;
  ErrorOr<long> now = monotonic();
  if (!now)
    return now;

  const long begin = seconds.value() * SECOND;
  const long time = now.value() + offset.load(cpp::MemoryOrder::RELAXED);
  if (time >= begin && time < begin + SECOND)
    return time;
  // The monotonic clock is a little ahead of the time of day.
  if (time >= begin + SECOND && time < begin + 2 * SECOND)
    return begin + SECOND - 1;
  offset.store(begin - now.value(), cpp::MemoryOrder::RELAXED);
  return begin;
}

ErrorOr<int> clock_gettime(clockid_t clockid, timespec *ts) {
  // The kernel does not tell how long a program or a thread has run.
  if (clockid != CLOCK_REALTIME && clockid != CLOCK_MONOTONIC)
    return Error(EINVAL);

  ErrorOr<long> nanoseconds =
      clockid == CLOCK_REALTIME ? realtime() : monotonic();
  if (!nanoseconds)
    return Error(nanoseconds.error());
  ts->tv_sec = static_cast<time_t>(nanoseconds.value() / 1_s_ns);
  ts->tv_nsec = static_cast<long>(nanoseconds.value() % 1_s_ns);
  return 0;
}

} // namespace internal
} // namespace LIBC_NAMESPACE_DECL
