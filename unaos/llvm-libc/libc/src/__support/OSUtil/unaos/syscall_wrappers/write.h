//===-- Syscall wrapper for SYS_FILE_WRITE ----------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_WRITE_H
#define LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_WRITE_H

#include "hdr/types/size_t.h"
#include "hdr/types/ssize_t.h"
#include "src/__support/OSUtil/unaos/syscall.h" // syscall_checked
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"
#include <sys/syscall.h> // For syscall numbers

namespace LIBC_NAMESPACE_DECL {
namespace unaos_syscalls {

// One call moves at most UNAOS_IO_MAX bytes. |offset| is UNAOS_AT_POSITION for
// the position of the file, which then moves.
LIBC_INLINE ErrorOr<ssize_t>
write(int fd, const void *buf, size_t count,
      unsigned long long offset = UNAOS_AT_POSITION) {
  if (count > UNAOS_IO_MAX)
    count = UNAOS_IO_MAX;
  return syscall_checked<ssize_t>(SYS_FILE_WRITE, fd, buf, count, offset);
}

} // namespace unaos_syscalls
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_WRITE_H
