//===-- Syscall wrapper for SYS_FILE_STAT and SYS_PATH_STAT -----*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_STAT_H
#define LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_STAT_H

#include "src/__support/CPP/string_view.h"
#include "src/__support/OSUtil/unaos/syscall.h" // syscall_checked
#include "src/__support/OSUtil/unaos/syscall_wrappers/full_path.h"
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"
#include <sys/syscall.h> // For syscall numbers

namespace LIBC_NAMESPACE_DECL {
namespace unaos_syscalls {

LIBC_INLINE ErrorOr<int> fstat(int fd, unaos_stat *buf) {
  return syscall_checked<int>(SYS_FILE_STAT, fd, buf, sizeof(*buf));
}

LIBC_INLINE ErrorOr<int> stat(cpp::string_view path, unaos_stat *buf) {
  FullPath full_path;
  auto view = full_path.resolve(path);
  if (!view)
    return Error(view.error());
  return syscall_checked<int>(SYS_PATH_STAT, view.value().data(),
                              view.value().size(), buf, sizeof(*buf));
}

} // namespace unaos_syscalls
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_SYSCALL_WRAPPERS_STAT_H
