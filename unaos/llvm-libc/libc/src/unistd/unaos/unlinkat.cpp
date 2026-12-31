//===-- UnaOS implementation of unlinkat ----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/unistd/unlinkat.h"
#include "hdr/errno_macros.h"
#include "hdr/fcntl_macros.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/full_path.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, unlinkat, (int dfd, const char *path, int flags)) {
  if (flags & ~AT_REMOVEDIR) {
    libc_errno = EINVAL;
    return -1;
  }
  unaos_syscalls::FullPath full_path;
  auto view = full_path.resolve_at(dfd, path);
  if (!view) {
    libc_errno = view.error();
    return -1;
  }
  const char *name = view.value().data();
  const size_t length = view.value().size();
  const bool folder = flags & AT_REMOVEDIR;
  auto result =
      unaos_syscalls::is_full(view.value())
          ? unaos_syscalls::syscall_checked<int>(
                folder ? SYS_FOLDER_REMOVE : SYS_PATH_REMOVE, name, length)
          : unaos_syscalls::syscall_checked<int>(
                SYS_REMOVE_AT, dfd, name, length,
                folder ? UNAOS_REMOVE_FOLDER : UNAOS_REMOVE_FILE);
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
