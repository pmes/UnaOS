//===-- UnaOS implementation of recvmsg -----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/socket/recvmsg.h"
#include "hdr/sys_socket_macros.h"
#include "src/__support/OSUtil/unaos/joined_buffer.h"
#include "src/__support/OSUtil/unaos/net_address.h"
#include "src/__support/OSUtil/unaos/net_io.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(ssize_t, recvmsg,
                   (int sockfd, struct msghdr *msg, int flags)) {
  internal::JoinedBuffer buffer;
  if (const int error = buffer.join(msg->msg_iov, msg->msg_iovlen)) {
    libc_errno = error;
    return -1;
  }
  unaos_net_msg got;
  auto result = net::net_receive(sockfd, buffer.data, buffer.size, flags, got);
  if (!result) {
    libc_errno = result.error();
    return -1;
  }
  buffer.scatter(static_cast<size_t>(result.value()));
  net::copy_net_addr(got.addr, static_cast<struct sockaddr *>(msg->msg_name),
                     &msg->msg_namelen);
  // The kernel has no control messages.
  msg->msg_controllen = 0;
  msg->msg_flags = (got.got & UNAOS_NET_CUT) ? MSG_TRUNC : 0;
  return result.value();
}

} // namespace LIBC_NAMESPACE_DECL
