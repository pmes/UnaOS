//===-- Syscall wrapper for SYS_FILE_SET_TIMES ------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_SET_TIMES_H
#define LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_SET_TIMES_H

#include "hdr/fcntl_macros.h"
#include "src/__support/CPP/string_view.h"
#include "src/__support/OSUtil/unaos/syscall.h" // syscall_checked
#include "src/__support/OSUtil/unaos/syscall_wrappers/close.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/open.h"
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"
#include <sys/syscall.h> // For syscall numbers

namespace LIBC_NAMESPACE_DECL {
namespace unaos_syscalls {

// The answer says which of the times the volume keeps.
LIBC_INLINE ErrorOr<int> set_times(int fd, const unaos_times &times) {
  return syscall_checked<int>(SYS_FILE_SET_TIMES, fd, &times, sizeof(times));
}

LIBC_INLINE ErrorOr<int> set_times(int dfd, cpp::string_view path,
                                   const unaos_times &times) {
  auto fd = openat(dfd, path, O_RDONLY);
  if (!fd)
    return fd;
  auto result = set_times(fd.value(), times);
  close(fd.value());
  return result;
}

} // namespace unaos_syscalls
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_SET_TIMES_H
