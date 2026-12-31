//===-- UnaOS implementation of socket ------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/socket/socket.h"
#include "hdr/errno_macros.h"
#include "hdr/netinet_in_macros.h"
#include "hdr/sys_socket_macros.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, socket, (int domain, int type, int protocol)) {
  const int kind = type & ~(SOCK_CLOEXEC | SOCK_NONBLOCK);
  int error = 0;
  if (domain != AF_INET && domain != AF_INET6)
    error = EAFNOSUPPORT;
  else if (kind != SOCK_STREAM && kind != SOCK_DGRAM)
    error = EPROTOTYPE;
  else if (protocol != IPPROTO_IP &&
           protocol != (kind == SOCK_STREAM ? IPPROTO_TCP : IPPROTO_UDP))
    error = EPROTONOSUPPORT;
  if (error != 0) {
    libc_errno = error;
    return -1;
  }

  auto result = unaos_syscalls::syscall_checked<int>(
      SYS_NET_SOCKET, domain == AF_INET ? UNAOS_NET_V4 : UNAOS_NET_V6,
      kind == SOCK_STREAM ? UNAOS_NET_STREAM : UNAOS_NET_DATAGRAM);
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  if (type & SOCK_NONBLOCK)
    syscall_impl<long>(SYS_FILE_FLAGS, result.value(), UNAOS_FLAG_NOWAIT,
                       UNAOS_FLAG_NOWAIT);
  return result.value();
}

} // namespace LIBC_NAMESPACE_DECL
