//===-- Sending and receiving on sockets ------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_NET_IO_H
#define LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_NET_IO_H

#include "hdr/errno_macros.h"
#include "hdr/stdint_proxy.h"
#include "hdr/sys_socket_macros.h"
#include "hdr/types/size_t.h"
#include "hdr/types/ssize_t.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/common.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"
#include <sys/syscall.h> // For syscall numbers

namespace LIBC_NAMESPACE_DECL {
namespace net {

LIBC_INLINE ErrorOr<ssize_t> net_send(int fd, const void *buf, size_t len,
                                      int flags, const unaos_net_addr &to) {
  if (flags & ~(MSG_DONTWAIT | MSG_NOSIGNAL))
    return Error(EOPNOTSUPP);
  unaos_net_msg msg = {};
  msg.buf = reinterpret_cast<uintptr_t>(buf);
  msg.len = len;
  msg.flags = (flags & MSG_DONTWAIT) ? UNAOS_NET_NOWAIT : 0;
  msg.addr = to;
  return unaos_syscalls::syscall_checked<ssize_t>(SYS_NET_SEND, fd, &msg,
                                                  sizeof(msg));
}

LIBC_INLINE ErrorOr<ssize_t> net_receive(int fd, void *buf, size_t len,
                                         int flags, unaos_net_msg &msg) {
  if (flags & ~(MSG_DONTWAIT | MSG_NOSIGNAL | MSG_PEEK | MSG_WAITALL))
    return Error(EOPNOTSUPP);
  msg = {};
  msg.flags = ((flags & MSG_DONTWAIT) ? UNAOS_NET_NOWAIT : 0) |
              ((flags & MSG_PEEK) ? UNAOS_NET_PEEK : 0);
  // What is only looked at would be the same bytes again.
  const bool whole = (flags & MSG_WAITALL) && !(flags & MSG_PEEK) &&
                     syscall_impl<long>(SYS_NET_OPTION, fd, UNAOS_NET_OPT_KIND,
                                        0, 0) == UNAOS_NET_STREAM;
  size_t done = 0;
  do {
    msg.buf = reinterpret_cast<uintptr_t>(buf) + done;
    msg.len = len - done;
    auto result = unaos_syscalls::syscall_checked<ssize_t>(SYS_NET_RECV, fd,
                                                           &msg, sizeof(msg));
    // What is here already is not lost. The kernel tells an error of the
    // connection once, so after it comes only its end.
    if (!result && done == 0)
      return result;
    if (!result || result.value() == 0)
      break;
    done += static_cast<size_t>(result.value());
  } while (whole && done < len);
  return static_cast<ssize_t>(done);
}

} // namespace net
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_NET_IO_H
