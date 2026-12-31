//===-- UnaOS implementation of ioctl -------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/ioctl/ioctl.h"
#include "hdr/errno_macros.h"
#include "hdr/types/struct_winsize.h"
#include "include/llvm-libc-macros/sys-ioctl-macros.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include <stdarg.h>

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, ioctl, (int fd, unsigned long request, ...)) {
  va_list varargs;
  va_start(varargs, request);
  void *data = va_arg(varargs, void *);
  va_end(varargs);

  switch (request) {
  case TIOCGWINSZ: {
    auto result =
        unaos_syscalls::syscall_checked<unsigned long>(SYS_CONSOLE_SIZE, fd);
    if (!result) {
      libc_errno = result.error();
      return -1;
    }
    struct winsize *size = static_cast<struct winsize *>(data);
    *size = {};
    size->ws_col = static_cast<unsigned short>(result.value());
    size->ws_row = static_cast<unsigned short>(result.value() >> 32);
    return 0;
  }
  case FIONREAD: {
    // The kernel counts for a socket only.
    auto result = unaos_syscalls::syscall_checked<int>(
        SYS_NET_OPTION, fd, UNAOS_NET_OPT_READABLE, 0, 0);
    if (!result) {
      libc_errno = result.error() == ENOTSOCK ? ENOTTY : result.error();
      return -1;
    }
    *static_cast<int *>(data) = result.value();
    return 0;
  }
  case FIONBIO: {
    auto result = unaos_syscalls::syscall_checked<int>(
        SYS_FILE_FLAGS, fd, UNAOS_FLAG_NOWAIT,
        *static_cast<const int *>(data) != 0 ? UNAOS_FLAG_NOWAIT : 0);
    if (!result) {
      libc_errno = result.error();
      return -1;
    }
    return 0;
  }
  default:
    libc_errno = ENOTTY;
    return -1;
  }
}

} // namespace LIBC_NAMESPACE_DECL
