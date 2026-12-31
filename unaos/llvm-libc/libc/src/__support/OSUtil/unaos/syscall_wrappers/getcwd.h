//===-- Syscall wrapper for SYS_CWD_GET -------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_GETCWD_H
#define LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_GETCWD_H

#include "hdr/errno_macros.h"
#include "hdr/types/size_t.h"
#include "hdr/types/ssize_t.h"
#include "src/__support/OSUtil/unaos/syscall.h" // syscall_checked
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"
#include <sys/syscall.h> // For syscall numbers

namespace LIBC_NAMESPACE_DECL {
namespace unaos_syscalls {

// Returns the length of the path, without the null character this adds.
LIBC_INLINE ErrorOr<ssize_t> getcwd(char *buf, size_t size) {
  ErrorOr<ssize_t> len = syscall_checked<ssize_t>(SYS_CWD_GET, buf, size);
  if (!len)
    return len;
  if (static_cast<size_t>(len.value()) >= size)
    return Error(ERANGE);
  buf[len.value()] = '\0';
  return len;
}

} // namespace unaos_syscalls
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_GETCWD_H
