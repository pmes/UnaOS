//===-- Implementation of unaos_wall_clock_is_set -------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/time/unaos/unaos_wall_clock_is_set.h"
#include "hdr/errno_macros.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, unaos_wall_clock_is_set, ()) {
  unaos_wall_time time;
  const int result = syscall_impl<int>(SYS_WALL_TIME, &time, sizeof(time));
  if (result == 0)
    return (time.flags & UNAOS_WALL_NOT_SET) == 0;
  // To go with the other of these in clock_gettime.cpp.
  return result == -ENOSYS && syscall_impl<long>(SYS_TIME) >= 0;
}

} // namespace LIBC_NAMESPACE_DECL
