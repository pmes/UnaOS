//===-- UnaOS implementation of flock -------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/file/flock.h"
#include "hdr/errno_macros.h"
#include "include/llvm-libc-macros/sys-file-macros.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/file_lock.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For the operations.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, flock, (int fd, int operation)) {
  const bool wait = !(operation & LOCK_NB);
  int kernel_operation;
  switch (operation & ~LOCK_NB) {
  case LOCK_SH:
    kernel_operation = wait ? UNAOS_LOCK_SHARED : UNAOS_LOCK_TRY_SHARED;
    break;
  case LOCK_EX:
    kernel_operation = wait ? UNAOS_LOCK_EXCLUSIVE : UNAOS_LOCK_TRY_EXCLUSIVE;
    break;
  case LOCK_UN:
    kernel_operation = UNAOS_LOCK_UNLOCK;
    break;
  default:
    libc_errno = EINVAL;
    return -1;
  }
  auto result = unaos_syscalls::lock_file(fd, kernel_operation);
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
