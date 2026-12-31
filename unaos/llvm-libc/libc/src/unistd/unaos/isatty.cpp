//===-- UnaOS implementation of isatty ------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/unistd/isatty.h"
#include "hdr/errno_macros.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/stat.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, isatty, (int fd)) {
  unaos_stat buf;
  auto result = unaos_syscalls::fstat(fd, &buf);
  if (!result) {
    libc_errno = result.error();
    return 0;
  }
  if (buf.kind == UNAOS_KIND_CONSOLE)
    return 1;
  libc_errno = ENOTTY;
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
