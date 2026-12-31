//===-- UnaOS implementation of recvfrom ----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/socket/recvfrom.h"
#include "src/__support/OSUtil/unaos/net_address.h"
#include "src/__support/OSUtil/unaos/net_io.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(ssize_t, recvfrom,
                   (int sockfd, void *__restrict buf, size_t len, int flags,
                    struct sockaddr *__restrict src_addr,
                    socklen_t *__restrict addrlen)) {
  unaos_net_msg msg;
  auto result = net::net_receive(sockfd, buf, len, flags, msg);
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  net::copy_net_addr(msg.addr, src_addr, addrlen);
  return result.value();
}

} // namespace LIBC_NAMESPACE_DECL
