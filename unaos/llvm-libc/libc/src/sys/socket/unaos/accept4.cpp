//===-- UnaOS implementation of accept4 -----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/socket/accept4.h"
#include "hdr/errno_macros.h"
#include "hdr/sys_socket_macros.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/OSUtil/unaos/net_address.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, accept4,
                   (int sockfd, struct sockaddr *__restrict addr,
                    socklen_t *__restrict addrlen, int flags)) {
  if (flags & ~(SOCK_CLOEXEC | SOCK_NONBLOCK)) {
    libc_errno = EINVAL;
    return -1;
  }
  unaos_net_addr peer = {};
  auto result = unaos_syscalls::syscall_checked<int>(SYS_NET_ACCEPT, sockfd,
                                                     &peer, sizeof(peer));
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  if (flags & SOCK_NONBLOCK)
    syscall_impl<long>(SYS_FILE_FLAGS, result.value(), UNAOS_FLAG_NOWAIT,
                       UNAOS_FLAG_NOWAIT);
  net::copy_net_addr(peer, addr, addrlen);
  return result.value();
}

} // namespace LIBC_NAMESPACE_DECL
