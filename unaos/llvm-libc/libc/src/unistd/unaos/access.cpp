//===-- UnaOS implementation of access ------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/unistd/access.h"
#include "hdr/errno_macros.h"
#include "hdr/unistd_macros.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/stat.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, access, (const char *path, int mode)) {
  if (mode & ~(R_OK | W_OK | X_OK)) {
    libc_errno = EINVAL;
    return -1;
  }
  unaos_stat buf;
  // Files have no permission bits. What the program may not read is an error
  // here; whether it may be written shows when it is opened.
  auto result = unaos_syscalls::stat(path, &buf);
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
