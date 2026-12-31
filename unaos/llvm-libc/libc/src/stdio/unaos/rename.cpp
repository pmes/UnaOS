//===-- UnaOS implementation of rename ------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/stdio/rename.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/full_path.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, rename, (const char *oldpath, const char *newpath)) {
  unaos_syscalls::FullPath full_oldpath;
  auto from = full_oldpath.resolve(oldpath);
  if (!from) {
    libc_errno = from.error();
    return -1;
  }
  unaos_syscalls::FullPath full_newpath;
  auto to = full_newpath.resolve(newpath);
  if (!to) {
    libc_errno = to.error();
    return -1;
  }
  auto result = unaos_syscalls::syscall_checked<int>(
      SYS_PATH_RENAME, from.value().data(), from.value().size(),
      to.value().data(), to.value().size());
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
