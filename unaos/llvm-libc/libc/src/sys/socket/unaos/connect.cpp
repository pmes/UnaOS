//===-- UnaOS implementation of connect -----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/socket/connect.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/OSUtil/unaos/net_address.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, connect,
                   (int sockfd, const struct sockaddr *addr,
                    socklen_t addrlen)) {
  auto address = net::to_net_addr(addr, addrlen);
  if (!address) {
    libc_errno = address.error();
    return -1;
  }
  auto result = unaos_syscalls::syscall_checked<int>(
      SYS_NET_CONNECT, sockfd, &address.value(), sizeof(unaos_net_addr));
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
