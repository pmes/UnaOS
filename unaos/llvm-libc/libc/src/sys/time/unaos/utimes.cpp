//===-- UnaOS implementation of utimes ------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/time/utimes.h"
#include "hdr/errno_macros.h"
#include "hdr/fcntl_macros.h"
#include "hdr/time_macros.h"
#include "hdr/types/struct_timespec.h"
#include "hdr/types/struct_timeval.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/close.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/open.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/__support/time/clock_gettime.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

static ErrorOr<unaos_times> to_unaos_times(const struct timeval *times) {
  unaos_times result = {};
  result.flags = UNAOS_STAT_HAS_MODIFIED | UNAOS_STAT_HAS_ACCESSED;
  if (times == nullptr) {
    timespec now;
    auto time = internal::clock_gettime(CLOCK_REALTIME, &now);
    if (!time)
      return Error(time.error());
    result.accessed = result.modified =
        static_cast<unsigned long long>(now.tv_sec);
    result.accessed_ns = result.modified_ns = static_cast<unsigned>(now.tv_nsec);
    return result;
  }
  // The kernel has no time before 1970.
  for (int i = 0; i < 2; ++i)
    if (times[i].tv_sec < 0 || times[i].tv_usec < 0 ||
        times[i].tv_usec >= 1000000)
      return Error(EINVAL);
  result.accessed = static_cast<unsigned long long>(times[0].tv_sec);
  result.accessed_ns = static_cast<unsigned>(times[0].tv_usec * 1000);
  result.modified = static_cast<unsigned long long>(times[1].tv_sec);
  result.modified_ns = static_cast<unsigned>(times[1].tv_usec * 1000);
  return result;
}

LLVM_LIBC_FUNCTION(int, utimes,
                   (const char *path, const struct timeval times[2])) {
  auto kernel_times = to_unaos_times(times);
  if (!kernel_times) {
    libc_errno = kernel_times.error();
    return -1;
  }
  auto fd = unaos_syscalls::open(path, O_RDONLY);
  if (!fd) {
    libc_errno = fd.error();
    return -1;
  }
  // The answer says which times the volume keeps. That is not an error.
  auto result = unaos_syscalls::syscall_checked<int>(
      SYS_FILE_SET_TIMES, fd.value(), &kernel_times.value(),
      sizeof(unaos_times));
  unaos_syscalls::close(fd.value());
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
