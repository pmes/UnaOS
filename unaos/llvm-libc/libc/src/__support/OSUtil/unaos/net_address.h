//===-- Addresses of sockets, C's and the kernel's --------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_NET_ADDRESS_H
#define LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_NET_ADDRESS_H

#include "hdr/errno_macros.h"
#include "hdr/sys_socket_macros.h"
#include "hdr/types/size_t.h"
#include "hdr/types/socklen_t.h"
#include "hdr/types/struct_sockaddr.h"
#include "hdr/types/struct_sockaddr_in.h"
#include "hdr/types/struct_sockaddr_in6.h"
#include "src/__support/common.h"
#include "src/__support/endian_internal.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"
#include "src/string/memory_utils/inline_memcpy.h"
#include <sys/syscall.h> // For syscall numbers

namespace LIBC_NAMESPACE_DECL {
namespace net {

// AF_UNSPEC is no address, which undoes the connect of a datagram socket.
LIBC_INLINE ErrorOr<unaos_net_addr> to_net_addr(const struct sockaddr *address,
                                                socklen_t length) {
  unaos_net_addr result = {};
  if (address == nullptr)
    return Error(EFAULT);
  if (length < sizeof(sa_family_t))
    return Error(EINVAL);
  switch (address->sa_family) {
  case AF_UNSPEC:
    return result;
  case AF_INET: {
    if (length < sizeof(struct sockaddr_in))
      return Error(EINVAL);
    const auto &in = *reinterpret_cast<const struct sockaddr_in *>(address);
    result.family = UNAOS_NET_V4;
    result.port = Endian::to_big_endian(in.sin_port);
    inline_memcpy(result.addr, &in.sin_addr, sizeof(in.sin_addr));
    return result;
  }
  case AF_INET6: {
    if (length < sizeof(struct sockaddr_in6))
      return Error(EINVAL);
    const auto &in = *reinterpret_cast<const struct sockaddr_in6 *>(address);
    result.family = UNAOS_NET_V6;
    result.port = Endian::to_big_endian(in.sin6_port);
    result.flow = Endian::to_big_endian(in.sin6_flowinfo);
    inline_memcpy(result.addr, &in.sin6_addr, sizeof(in.sin6_addr));
    result.scope = in.sin6_scope_id;
    return result;
  }
  default:
    return Error(EAFNOSUPPORT);
  }
}

union SocketAddress {
  struct sockaddr any;
  struct sockaddr_in in;
  struct sockaddr_in6 in6;
};

// The length of what it writes; 0 for no address.
LIBC_INLINE socklen_t from_net_addr(const unaos_net_addr &address,
                                    SocketAddress &out) {
  out = {};
  if (address.family == UNAOS_NET_V4) {
    out.in.sin_family = AF_INET;
    out.in.sin_port = Endian::to_big_endian(address.port);
    inline_memcpy(&out.in.sin_addr, address.addr, sizeof(out.in.sin_addr));
    return sizeof(out.in);
  }
  if (address.family == UNAOS_NET_V6) {
    out.in6.sin6_family = AF_INET6;
    out.in6.sin6_port = Endian::to_big_endian(address.port);
    out.in6.sin6_flowinfo = Endian::to_big_endian(uint32_t(address.flow));
    inline_memcpy(&out.in6.sin6_addr, address.addr, sizeof(out.in6.sin6_addr));
    out.in6.sin6_scope_id = address.scope;
    return sizeof(out.in6);
  }
  return 0;
}

// As accept and its kind give an address back: what does not fit is cut off,
// and |length| gets the whole length.
LIBC_INLINE void copy_net_addr(const unaos_net_addr &address,
                               struct sockaddr *to, socklen_t *length) {
  if (to == nullptr || length == nullptr)
    return;
  SocketAddress whole;
  const socklen_t size = from_net_addr(address, whole);
  inline_memcpy(to, &whole, *length < size ? *length : size);
  *length = size;
}

} // namespace net
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_OSUTIL_UNAOS_NET_ADDRESS_H
