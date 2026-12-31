//===-- Syscall wrapper for SYS_FILE_DUP ------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_DUP_H
#define LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_DUP_H

#include "hdr/errno_macros.h"
#include "src/__support/OSUtil/unaos/syscall.h" // syscall_checked
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"
#include <sys/syscall.h> // For syscall numbers

namespace LIBC_NAMESPACE_DECL {
namespace unaos_syscalls {

// The new descriptor is the lowest which is free.
LIBC_INLINE ErrorOr<int> dup(int fd) {
  return syscall_checked<int>(SYS_FILE_DUP, fd, UNAOS_ANY_HANDLE);
}

LIBC_INLINE ErrorOr<int> dup2(int oldfd, int newfd) {
  // As the kernel reads it, -1 asks for any descriptor.
  if (newfd < 0)
    return Error(EBADF);
  return syscall_checked<int>(SYS_FILE_DUP, oldfd, newfd);
}

} // namespace unaos_syscalls
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_DUP_H
