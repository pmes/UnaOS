//===-- UnaOS implementation of sendto ------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/socket/sendto.h"
#include "hdr/errno_macros.h"
#include "src/__support/OSUtil/unaos/net_address.h"
#include "src/__support/OSUtil/unaos/net_io.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(ssize_t, sendto,
                   (int sockfd, const void *buf, size_t len, int flags,
                    const struct sockaddr *dest_addr, socklen_t addrlen)) {
  unaos_net_addr to = {};
  if (dest_addr != nullptr) {
    auto address = net::to_net_addr(dest_addr, addrlen);
    if (address && address.value().family == 0)
      address = Error(EAFNOSUPPORT);
    if (!address) {
      libc_errno = address.error();
      return -1;
    }
    to = address.value();
  }
  auto result = net::net_send(sockfd, buf, len, flags, to);
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  return result.value();
}

} // namespace LIBC_NAMESPACE_DECL
