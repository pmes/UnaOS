//===-- UnaOS implementation of usleep ------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/unistd/usleep.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/sleep.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, usleep, (useconds_t microseconds)) {
  constexpr useconds_t SECOND = 1'000'000;
  auto result =
      unaos_syscalls::sleep({static_cast<time_t>(microseconds / SECOND),
                             static_cast<long>(microseconds % SECOND) * 1000});
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
