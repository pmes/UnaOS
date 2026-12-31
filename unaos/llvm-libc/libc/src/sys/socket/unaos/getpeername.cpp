//===-- UnaOS implementation of getpeername -------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/socket/getpeername.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/OSUtil/unaos/net_address.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, getpeername,
                   (int sockfd, struct sockaddr *__restrict addr,
                    socklen_t *__restrict addrlen)) {
  unaos_net_addr address = {};
  auto result = unaos_syscalls::syscall_checked<int>(
      SYS_NET_ADDR, sockfd, UNAOS_NET_PEER, &address, sizeof(address));
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  net::copy_net_addr(address, addr, addrlen);
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
