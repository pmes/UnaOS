//===-- UnaOS implementation of getcwd ------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/unistd/getcwd.h"
#include "hdr/errno_macros.h"
#include "hdr/limits_macros.h"
#include "src/__support/CPP/optional.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/getcwd.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/string/allocating_string_utils.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(char *, getcwd, (char *buf, size_t size)) {
  if (buf == nullptr) {
    // Return the path in a buffer from malloc, as glibc does.
    char pathbuf[PATH_MAX];
    ErrorOr<ssize_t> length = unaos_syscalls::getcwd(pathbuf, PATH_MAX);
    if (!length) {
      libc_errno = length.error();
      return nullptr;
    }

    cpp::optional<char *> cwd = internal::strdup(pathbuf);
    if (!cwd) {
      libc_errno = ENOMEM;
      return nullptr;
    }
    return *cwd;
  }

  if (size == 0) {
    libc_errno = EINVAL;
    return nullptr;
  }

  ErrorOr<ssize_t> length = unaos_syscalls::getcwd(buf, size);
  if (!length) {
    libc_errno = length.error();
    return nullptr;
  }
  return buf;
}

} // namespace LIBC_NAMESPACE_DECL
