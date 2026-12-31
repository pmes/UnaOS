//===-- UnaOS implementation of Futex ---------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_THREADS_UNAOS_FUTEX_UTILS_H
#define LLVM_LIBC_SRC___SUPPORT_THREADS_UNAOS_FUTEX_UTILS_H

#include "hdr/errno_macros.h"
#include "hdr/stdint_proxy.h"
#include "src/__support/CPP/atomic.h"
#include "src/__support/CPP/limits.h"
#include "src/__support/CPP/optional.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/attributes.h"
#include "src/__support/macros/config.h"
#include "src/__support/time/abs_timeout.h"
#include "src/__support/time/clock_gettime.h"
#include "src/__support/time/units.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

using FutexWordType = uint32_t;

class Futex : public cpp::Atomic<FutexWordType> {
  // The kernel takes the time from now on in nanoseconds. Return 0 if |timeout|
  // has passed.
  LIBC_INLINE static ErrorOr<unsigned long long>
  time_left(const internal::AbsTimeout &timeout) {
    using namespace time_units;
    timespec now;
    ErrorOr<int> result = internal::clock_gettime(
        timeout.is_realtime() ? CLOCK_REALTIME : CLOCK_MONOTONIC, &now);
    if (!result)
      return cpp::unexpected(result.error());
    const timespec &end = timeout.get_timespec();
    if (end.tv_sec < now.tv_sec ||
        (end.tv_sec == now.tv_sec && end.tv_nsec <= now.tv_nsec))
      return 0;
    unsigned long long seconds = end.tv_sec - now.tv_sec;
    // Some hundred years. The caller waits again if it is not enough.
    constexpr unsigned long long SECONDS_MAX = 0xffffffff;
    if (seconds > SECONDS_MAX)
      seconds = SECONDS_MAX;
    return seconds * 1_s_ns + end.tv_nsec - now.tv_nsec;
  }

public:
  using Timeout = internal::AbsTimeout;
  LIBC_INLINE constexpr Futex(FutexWordType value)
      : cpp::Atomic<FutexWordType>(value) {}
  LIBC_INLINE Futex &operator=(FutexWordType value) {
    cpp::Atomic<FutexWordType>::store(value);
    return *this;
  }

  // The words of different programs are never the same memory, so |is_shared|
  // changes nothing here and below.
  LIBC_INLINE ErrorOr<int> wait(FutexWordType expected,
                                cpp::optional<Timeout> timeout = cpp::nullopt,
                                [[maybe_unused]] bool is_shared = false) {
    for (;;) {
      if (this->load(cpp::MemoryOrder::RELAXED) != expected)
        return 0;

      unsigned long long nanoseconds = UNAOS_NO_TIMEOUT;
      if (timeout) {
        ErrorOr<unsigned long long> left = time_left(*timeout);
        if (!left)
          return cpp::unexpected(left.error());
        if (left.value() == 0)
          return cpp::unexpected(ETIMEDOUT);
        nanoseconds = left.value();
      }

      int ret = syscall_impl<int>(
          /*syscall_number=*/SYS_FUTEX_WAIT_FOR,
          /*futex_addr=*/this,
          /*expected=*/expected,
          /*timeout=*/nanoseconds);

      // The clock decides whether the time is up.
      if (ret == -ETIMEDOUT)
        continue;

      // EAGAIN is treated as a normal finish, as the value has changed.
      if (ret == -EAGAIN)
        return 0;

      if (ret < 0)
        return cpp::unexpected(-ret);
      return ret;
    }
  }

  LIBC_INLINE ErrorOr<int> notify_one([[maybe_unused]] bool is_shared = false) {
    return unaos_syscalls::syscall_checked<int>(
        /*syscall_number=*/SYS_FUTEX,
        /*futex_addr=*/this,
        /*op=*/UNAOS_FUTEX_WAKE,
        /*wake_limit=*/1);
  }

  LIBC_INLINE ErrorOr<int> notify_all([[maybe_unused]] bool is_shared = false) {
    return unaos_syscalls::syscall_checked<int>(
        /*syscall_number=*/SYS_FUTEX,
        /*futex_addr=*/this,
        /*op=*/UNAOS_FUTEX_WAKE,
        /*wake_limit=*/cpp::numeric_limits<int>::max());
  }

  // The kernel cannot move a waiter to another word. Callers wake the waiter
  // instead.
  LIBC_INLINE ErrorOr<int> requeue_to(Futex &, cpp::optional<FutexWordType>,
                                      int, int,
                                      [[maybe_unused]] bool is_shared = false) {
    return cpp::unexpected(ENOSYS);
  }
};

static_assert(__is_standard_layout(Futex),
              "Futex must be a standard layout type.");

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_THREADS_UNAOS_FUTEX_UTILS_H
