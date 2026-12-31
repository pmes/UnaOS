//===-- UnaOS implementation of sendmsg -----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/socket/sendmsg.h"
#include "hdr/errno_macros.h"
#include "src/__support/OSUtil/unaos/joined_buffer.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/sys/socket/sendto.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(ssize_t, sendmsg,
                   (int sockfd, const struct msghdr *msg, int flags)) {
  // The kernel has no control messages.
  if (msg->msg_controllen != 0) {
    libc_errno = EOPNOTSUPP;
    return -1;
  }
  internal::JoinedBuffer buffer;
  if (const int error = buffer.join(msg->msg_iov, msg->msg_iovlen)) {
    libc_errno = error;
    return -1;
  }
  buffer.gather();
  return LIBC_NAMESPACE::sendto(
      sockfd, buffer.data, buffer.size, flags,
      static_cast<const struct sockaddr *>(msg->msg_name), msg->msg_namelen);
}

} // namespace LIBC_NAMESPACE_DECL
