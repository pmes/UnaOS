//===-- Times as the kernel takes them --------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC_SYS_STAT_UNAOS_TIMES_UTILS_H
#define LLVM_LIBC_SRC_SYS_STAT_UNAOS_TIMES_UTILS_H

#include "hdr/errno_macros.h"
#include "hdr/sys_stat_macros.h"
#include "hdr/time_macros.h"
#include "hdr/types/struct_timespec.h"
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"
#include "src/__support/time/clock_gettime.h"

#include <sys/syscall.h> // For unaos_times.

namespace LIBC_NAMESPACE_DECL {

// |times| are the access time and the modification time; null means now.
LIBC_INLINE ErrorOr<unaos_times> to_unaos_times(const timespec *times) {
  constexpr timespec NOW[2] = {{0, UTIME_NOW}, {0, UTIME_NOW}};
  if (times == nullptr)
    times = NOW;

  timespec now = {};
  if (times[0].tv_nsec == UTIME_NOW || times[1].tv_nsec == UTIME_NOW) {
    auto result = internal::clock_gettime(CLOCK_REALTIME, &now);
    if (!result)
      return Error(result.error());
  }

  constexpr unsigned FLAGS[2] = {UNAOS_STAT_HAS_ACCESSED,
                                 UNAOS_STAT_HAS_MODIFIED};
  timespec values[2] = {};
  unsigned flags = 0;
  for (int i = 0; i < 2; ++i) {
    if (times[i].tv_nsec == UTIME_OMIT)
      continue;
    values[i] = times[i].tv_nsec == UTIME_NOW ? now : times[i];
    // The kernel has no time before 1970.
    if (values[i].tv_sec < 0 || values[i].tv_nsec < 0 ||
        values[i].tv_nsec >= 1000000000)
      return Error(EINVAL);
    flags |= FLAGS[i];
  }

  unaos_times result = {};
  result.flags = flags;
  result.accessed = static_cast<unsigned long long>(values[0].tv_sec);
  result.accessed_ns = static_cast<unsigned>(values[0].tv_nsec);
  result.modified = static_cast<unsigned long long>(values[1].tv_sec);
  result.modified_ns = static_cast<unsigned>(values[1].tv_nsec);
  return result;
}

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC_SYS_STAT_UNAOS_TIMES_UTILS_H
