//===-- The names of a socket's options -------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC_SYS_SOCKET_UNAOS_OPTIONS_H
#define LLVM_LIBC_SRC_SYS_SOCKET_UNAOS_OPTIONS_H

#include "hdr/netinet_in_macros.h"
#include "hdr/sys_socket_macros.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <sys/syscall.h> // For syscall numbers

namespace LIBC_NAMESPACE_DECL {
namespace internal {

enum class OptionForm {
  NUMBER,       // An int, and the same number as the kernel's.
  BYTE,         // The same, and a program may also give an unsigned char.
  KIND,         // SOCK_STREAM or SOCK_DGRAM.
  DOMAIN,       // AF_INET or AF_INET6.
  PROTOCOL,     // IPPROTO_TCP or IPPROTO_UDP.
  LINGER,       // struct linger.
  TIME,         // struct timeval.
  IPV4_ADDRESS, // struct in_addr, or a struct ip_mreq or ip_mreqn.
  IPV4_GROUP,   // struct ip_mreq or ip_mreqn, to join or to leave.
  IPV6_GROUP,   // struct ipv6_mreq, to join or to leave.
};

struct SocketOption {
  int level;
  int name;
  OptionForm form;
  int option; // The kernel's; for a group 1 to join, 2 to leave.
  bool read_only;
};

LIBC_INLINE const SocketOption *find_option(int level, int name) {
  static constexpr SocketOption OPTIONS[] = {
      {SOL_SOCKET, SO_ERROR, OptionForm::NUMBER, UNAOS_NET_OPT_ERROR, true},
      {SOL_SOCKET, SO_TYPE, OptionForm::KIND, UNAOS_NET_OPT_KIND, true},
      {SOL_SOCKET, SO_DOMAIN, OptionForm::DOMAIN, UNAOS_NET_OPT_FAMILY, true},
      {SOL_SOCKET, SO_PROTOCOL, OptionForm::PROTOCOL, UNAOS_NET_OPT_KIND, true},
      {SOL_SOCKET, SO_ACCEPTCONN, OptionForm::NUMBER, UNAOS_NET_OPT_LISTENING,
       true},
      // The kernel lets a stream take a port that only old connections still
      // have in any case, and never lets two listen on one.
      {SOL_SOCKET, SO_REUSEADDR, OptionForm::NUMBER, UNAOS_NET_OPT_SHARE_PORT,
       false},
      {SOL_SOCKET, SO_BROADCAST, OptionForm::NUMBER, UNAOS_NET_OPT_BROADCAST,
       false},
      {SOL_SOCKET, SO_SNDBUF, OptionForm::NUMBER, UNAOS_NET_OPT_SEND_SIZE,
       false},
      {SOL_SOCKET, SO_RCVBUF, OptionForm::NUMBER, UNAOS_NET_OPT_RECV_SIZE,
       false},
      {SOL_SOCKET, SO_KEEPALIVE, OptionForm::NUMBER, UNAOS_NET_OPT_KEEPALIVE,
       false},
      {SOL_SOCKET, SO_LINGER, OptionForm::LINGER, UNAOS_NET_OPT_LINGER, false},
      {SOL_SOCKET, SO_RCVTIMEO, OptionForm::TIME, UNAOS_NET_OPT_READ_TIMEOUT,
       false},
      {SOL_SOCKET, SO_SNDTIMEO, OptionForm::TIME, UNAOS_NET_OPT_WRITE_TIMEOUT,
       false},
      {IPPROTO_TCP, TCP_NODELAY, OptionForm::NUMBER, UNAOS_NET_OPT_NODELAY,
       false},
      {IPPROTO_TCP, TCP_KEEPIDLE, OptionForm::NUMBER, UNAOS_NET_OPT_KEEP_IDLE,
       false},
      {IPPROTO_TCP, TCP_KEEPINTVL, OptionForm::NUMBER, UNAOS_NET_OPT_KEEP_EVERY,
       false},
      {IPPROTO_TCP, TCP_KEEPCNT, OptionForm::NUMBER, UNAOS_NET_OPT_KEEP_COUNT,
       false},
      {IPPROTO_IP, IP_TTL, OptionForm::NUMBER, UNAOS_NET_OPT_TTL_V4, false},
      {IPPROTO_IP, IP_TOS, OptionForm::NUMBER, UNAOS_NET_OPT_TOS_V4, false},
      {IPPROTO_IP, IP_MULTICAST_IF, OptionForm::IPV4_ADDRESS,
       UNAOS_NET_OPT_GROUP_IFACE_V4, false},
      {IPPROTO_IP, IP_MULTICAST_TTL, OptionForm::BYTE,
       UNAOS_NET_OPT_GROUP_TTL_V4, false},
      {IPPROTO_IP, IP_MULTICAST_LOOP, OptionForm::BYTE,
       UNAOS_NET_OPT_GROUP_LOOP_V4, false},
      {IPPROTO_IP, IP_ADD_MEMBERSHIP, OptionForm::IPV4_GROUP, 1, false},
      {IPPROTO_IP, IP_DROP_MEMBERSHIP, OptionForm::IPV4_GROUP, 2, false},
      {IPPROTO_IPV6, IPV6_UNICAST_HOPS, OptionForm::NUMBER,
       UNAOS_NET_OPT_HOPS_V6, false},
      {IPPROTO_IPV6, IPV6_V6ONLY, OptionForm::NUMBER, UNAOS_NET_OPT_ONLY_V6,
       false},
      {IPPROTO_IPV6, IPV6_MULTICAST_IF, OptionForm::NUMBER,
       UNAOS_NET_OPT_GROUP_IFACE_V6, false},
      {IPPROTO_IPV6, IPV6_MULTICAST_HOPS, OptionForm::NUMBER,
       UNAOS_NET_OPT_GROUP_HOPS_V6, false},
      {IPPROTO_IPV6, IPV6_MULTICAST_LOOP, OptionForm::NUMBER,
       UNAOS_NET_OPT_GROUP_LOOP_V6, false},
      {IPPROTO_IPV6, IPV6_JOIN_GROUP, OptionForm::IPV6_GROUP, 1, false},
      {IPPROTO_IPV6, IPV6_LEAVE_GROUP, OptionForm::IPV6_GROUP, 2, false},
  };
  for (const SocketOption &option : OPTIONS)
    if (option.level == level && option.name == name)
      return &option;
  return nullptr;
}

} // namespace internal
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC_SYS_SOCKET_UNAOS_OPTIONS_H
