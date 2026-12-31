//===-- UnaOS implementation of futimens ----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/stat/futimens.h"
#include "hdr/types/struct_timespec.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/set_times.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/sys/stat/unaos/times_utils.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, futimens, (int fd, const struct timespec times[2])) {
  auto kernel_times = to_unaos_times(times);
  if (!kernel_times) {
    libc_errno = kernel_times.error();
    return -1;
  }
  // That the volume does not keep one of them is not an error.
  auto result = unaos_syscalls::set_times(fd, kernel_times.value());
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
