//===-- UnaOS implementation of fstatat -----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/stat/fstatat.h"
#include "hdr/errno_macros.h"
#include "hdr/fcntl_macros.h"
#include "hdr/types/struct_stat.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/stat.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/sys/stat/unaos/stat_utils.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, fstatat,
                   (int dfd, const char *__restrict path,
                    struct stat *__restrict statbuf, int flags)) {
  // There are no symbolic links to follow.
  if (flags & ~AT_SYMLINK_NOFOLLOW) {
    libc_errno = EINVAL;
    return -1;
  }
  unaos_stat buf;
  auto result = unaos_syscalls::fstatat(dfd, path, &buf);
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  from_unaos_stat(buf, statbuf);
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
