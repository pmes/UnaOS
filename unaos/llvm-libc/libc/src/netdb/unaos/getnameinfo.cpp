//===-- UnaOS implementation of getnameinfo -------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/netdb/getnameinfo.h"
#include "hdr/netdb_macros.h"
#include "hdr/types/size_t.h"
#include "hdr/types/socklen_t.h"
#include "hdr/types/struct_sockaddr.h"
#include "hdr/types/struct_sockaddr_in.h"
#include "hdr/types/struct_sockaddr_in6.h"
#include "src/__support/CPP/string_view.h"
#include "src/__support/OSUtil/unaos/net_address.h"
#include "src/__support/common.h"
#include "src/__support/integer_to_string.h"
#include "src/__support/macros/config.h"
#include "src/__support/net/address.h"
#include "src/netdb/services.h"
#include "src/string/memory_utils/inline_memcpy.h"
#include "src/string/string_utils.h"

namespace LIBC_NAMESPACE_DECL {

// With the zero byte behind it.
static bool copy(cpp::string_view text, char *to, size_t size) {
  if (text.size() >= size)
    return false;
  inline_memcpy(to, text.data(), text.size());
  to[text.size()] = '\0';
  return true;
}

LLVM_LIBC_FUNCTION(int, getnameinfo,
                   (const struct sockaddr *__restrict address, socklen_t length,
                    char *__restrict node, socklen_t node_size,
                    char *__restrict service, socklen_t service_size,
                    int flags)) {
  if (flags &
      ~(NI_NUMERICHOST | NI_NUMERICSERV | NI_NOFQDN | NI_NAMEREQD | NI_DGRAM))
    return EAI_BADFLAGS;
  auto from = net::to_net_addr(address, length);
  if (!from || from.value().family == 0)
    return EAI_FAMILY;
  const bool wants_node = node != nullptr && node_size != 0;
  const bool wants_service = service != nullptr && service_size != 0;
  if (!wants_node && !wants_service)
    return EAI_NONAME;

  if (wants_node) {
    // The kernel does not find the name for an address.
    if (flags & NI_NAMEREQD)
      return EAI_NONAME;
    if (from.value().family == UNAOS_NET_V4) {
      const auto &in = *reinterpret_cast<const struct sockaddr_in *>(address);
      if (!net::ipv4_to_str(in.sin_addr, {node, node_size}))
        return EAI_OVERFLOW;
    } else {
      const auto &in = *reinterpret_cast<const struct sockaddr_in6 *>(address);
      if (!net::ipv6_to_str(in.sin6_addr, {node, node_size}))
        return EAI_OVERFLOW;
      if (in.sin6_scope_id != 0) {
        const size_t used = internal::string_length(node);
        const IntegerToString<uint32_t> scope(in.sin6_scope_id);
        if (used + 1 >= node_size ||
            !copy(scope.view(), node + used + 1, node_size - used - 1))
          return EAI_OVERFLOW;
        node[used] = '%';
      }
    }
  }
  if (wants_service) {
    const uint16_t port = from.value().port;
    const IntegerToString<uint16_t> number(port);
    cpp::string_view text = number.view();
    if (!(flags & NI_NUMERICSERV))
      for (const net::Service &known : net::SERVICES)
        if (known.port == port)
          text = known.name;
    if (!copy(text, service, service_size))
      return EAI_OVERFLOW;
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
