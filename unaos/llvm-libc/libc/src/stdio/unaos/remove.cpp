//===-- UnaOS implementation of remove ------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/stdio/remove.h"
#include "hdr/errno_macros.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/full_path.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, remove, (const char *path)) {
  unaos_syscalls::FullPath full_path;
  auto view = full_path.resolve(path);
  if (!view) {
    libc_errno = view.error();
    return -1;
  }
  auto result = unaos_syscalls::syscall_checked<int>(
      SYS_PATH_REMOVE, view.value().data(), view.value().size());
  if (!result && result.error() == EISDIR)
    result = unaos_syscalls::syscall_checked<int>(
        SYS_FOLDER_REMOVE, view.value().data(), view.value().size());
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
