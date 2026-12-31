//===-- UnaOS implementation of shutdown ----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/socket/shutdown.h"
#include "hdr/errno_macros.h"
#include "hdr/sys_socket_macros.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, shutdown, (int sockfd, int how)) {
  if (how != SHUT_RD && how != SHUT_WR && how != SHUT_RDWR) {
    libc_errno = EINVAL;
    return -1;
  }
  // The kernel has a bit for each direction.
  auto result =
      unaos_syscalls::syscall_checked<int>(SYS_NET_SHUTDOWN, sockfd, how + 1);
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
