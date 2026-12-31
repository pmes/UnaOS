//===-- UnaOS implementation of pipe2 -------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/unistd/pipe2.h"
#include "hdr/errno_macros.h"
#include "hdr/fcntl_macros.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, pipe2, (int pipefd[2], int flags)) {
  if ((flags & ~O_CLOEXEC) != 0) {
    libc_errno = EINVAL;
    return -1;
  }
  unsigned long long handles[2];
  auto result = unaos_syscalls::syscall_checked<int>(SYS_PIPE, handles);
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  pipefd[0] = static_cast<int>(handles[0]);
  pipefd[1] = static_cast<int>(handles[1]);
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
