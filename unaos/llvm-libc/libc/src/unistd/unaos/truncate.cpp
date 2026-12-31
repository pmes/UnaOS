//===-- UnaOS implementation of truncate ----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/unistd/truncate.h"
#include "hdr/errno_macros.h"
#include "hdr/fcntl_macros.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/close.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/open.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, truncate, (const char *path, off_t len)) {
  if (len < 0) {
    libc_errno = EINVAL;
    return -1;
  }
  auto fd = unaos_syscalls::open(path, O_WRONLY);
  if (!fd) {
    libc_errno = fd.error();
    return -1;
  }
  auto result =
      unaos_syscalls::syscall_checked<int>(SYS_FILE_SET_LEN, fd.value(), len);
  unaos_syscalls::close(fd.value());
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
