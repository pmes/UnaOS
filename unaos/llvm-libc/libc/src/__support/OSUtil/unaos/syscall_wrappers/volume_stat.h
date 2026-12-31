//===-- Syscall wrapper for SYS_VOLUME_STAT ---------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_VOLUME_STAT_H
#define LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_VOLUME_STAT_H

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

// The volume of an open file or folder.
LIBC_INLINE ErrorOr<int> volume_stat(int fd, unaos_volume_stat *buf) {
  return syscall_checked<int>(SYS_VOLUME_STAT, fd, buf, sizeof(*buf));
}

LIBC_INLINE ErrorOr<int> volume_stat(cpp::string_view path,
                                     unaos_volume_stat *buf) {
  auto fd = open(path, O_RDONLY);
  if (!fd)
    return fd;
  auto result = volume_stat(fd.value(), buf);
  close(fd.value());
  return result;
}

} // namespace unaos_syscalls
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_VOLUME_STAT_H
