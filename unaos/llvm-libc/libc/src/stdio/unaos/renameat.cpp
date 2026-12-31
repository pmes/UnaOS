//===-- UnaOS implementation of renameat ----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/stdio/renameat.h"
#include "hdr/errno_macros.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/full_path.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, renameat,
                   (int olddfd, const char *oldpath, int newdfd,
                    const char *newpath)) {
  unaos_syscalls::FullPath full_oldpath;
  auto from = full_oldpath.resolve_at(olddfd, oldpath);
  if (!from) {
    libc_errno = from.error();
    return -1;
  }
  unaos_syscalls::FullPath full_newpath;
  auto to = full_newpath.resolve_at(newdfd, newpath);
  if (!to) {
    libc_errno = to.error();
    return -1;
  }
  // The kernel has a call for two paths and one for two names in folders.
  const bool full = unaos_syscalls::is_full(from.value());
  if (full != unaos_syscalls::is_full(to.value())) {
    libc_errno = ENOTSUP;
    return -1;
  }
  unaos_rename_req req = {};
  req.from_folder = static_cast<unsigned long long>(olddfd);
  req.from_ptr = reinterpret_cast<unsigned long long>(from.value().data());
  req.from_len = from.value().size();
  req.to_folder = static_cast<unsigned long long>(newdfd);
  req.to_ptr = reinterpret_cast<unsigned long long>(to.value().data());
  req.to_len = to.value().size();
  auto result =
      full ? unaos_syscalls::syscall_checked<int>(
                 SYS_PATH_RENAME, from.value().data(), from.value().size(),
                 to.value().data(), to.value().size())
           : unaos_syscalls::syscall_checked<int>(SYS_RENAME_AT, &req,
                                                  sizeof(req));
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
