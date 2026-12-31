//===-- Syscall wrapper for SYS_FILE_SEEK -----------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_LSEEK_H
#define LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_LSEEK_H

#include "hdr/stdio_macros.h" // For SEEK_*
#include "hdr/types/off_t.h"
#include "src/__support/OSUtil/unaos/syscall.h" // syscall_checked
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"
#include <sys/syscall.h> // For syscall numbers

namespace LIBC_NAMESPACE_DECL {
namespace unaos_syscalls {

LIBC_INLINE ErrorOr<off_t> lseek(int fd, off_t offset, int whence) {
  static_assert(SEEK_SET == UNAOS_SEEK_START &&
                SEEK_CUR == UNAOS_SEEK_CURRENT && SEEK_END == UNAOS_SEEK_END);
  return syscall_checked<off_t>(SYS_FILE_SEEK, fd, offset, whence);
}

} // namespace unaos_syscalls
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_LSEEK_H
