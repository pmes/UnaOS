//===-- UnaOS implementation of mkdirat -----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/stat/mkdirat.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/full_path.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, mkdirat,
                   (int dfd, const char *path, [[maybe_unused]] mode_t mode)) {
  unaos_syscalls::FullPath full_path;
  auto view = full_path.resolve_at(dfd, path);
  if (!view) {
    libc_errno = view.error();
    return -1;
  }
  const char *name = view.value().data();
  const size_t length = view.value().size();
  auto result =
      unaos_syscalls::is_full(view.value())
          ? unaos_syscalls::syscall_checked<int>(SYS_FOLDER_MAKE, name, length)
          : unaos_syscalls::syscall_checked<int>(SYS_FOLDER_MAKE_AT, dfd, name,
                                                 length);
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
