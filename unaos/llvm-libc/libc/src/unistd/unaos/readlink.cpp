//===-- UnaOS implementation of readlink ----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/unistd/readlink.h"
#include "hdr/errno_macros.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/stat.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(ssize_t, readlink,
                   (const char *__restrict path,
                    [[maybe_unused]] char *__restrict buf,
                    [[maybe_unused]] size_t bufsize)) {
  unaos_stat stat_buf;
  auto result = unaos_syscalls::stat(path, &stat_buf);
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  // It exists, and there are no symbolic links.
  libc_errno = EINVAL;
  return -1;
}

} // namespace LIBC_NAMESPACE_DECL
