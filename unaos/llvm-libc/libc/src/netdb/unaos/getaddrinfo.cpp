//===-- UnaOS implementation of getaddrinfo -------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/netdb/getaddrinfo.h"
#include "hdr/errno_macros.h"
#include "hdr/func/malloc.h"
#include "hdr/inet-address-macros.h"
#include "hdr/netdb_macros.h"
#include "hdr/netinet_in_macros.h"
#include "hdr/sys_socket_macros.h"
#include "hdr/types/size_t.h"
#include "hdr/types/struct_addrinfo.h"
#include "src/__support/CPP/optional.h"
#include "src/__support/CPP/string_view.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/OSUtil/unaos/net_address.h"
#include "src/__support/common.h"
#include "src/__support/ctype_utils.h"
#include "src/__support/error_or.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/__support/net/address.h"
#include "src/netdb/freeaddrinfo.h"
#include "src/netdb/services.h"
#include "src/string/memory_utils/inline_memcpy.h"
#include "src/string/memory_utils/inline_memset.h"
#include "src/string/string_utils.h"

#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

namespace {

struct Addresses {
  static constexpr size_t MOST = 32;
  unaos_net_addr items[MOST];
  size_t count = 0;

  void add(uint16_t family, const void *address, size_t size,
           uint32_t scope = 0) {
    unaos_net_addr &item = items[count++];
    item = {};
    item.family = family;
    item.scope = scope;
    inline_memcpy(item.addr, address, size);
  }
};

// A decimal number up to |most|, and nothing else.
template <typename T>
cpp::optional<T> read_number(cpp::string_view text, uint64_t most) {
  if (text.empty())
    return cpp::nullopt;
  uint64_t value = 0;
  for (char c : text) {
    if (!internal::isdigit(c))
      return cpp::nullopt;
    value = value * 10 + static_cast<uint64_t>(internal::b36_char_to_int(c));
    if (value > most)
      return cpp::nullopt;
  }
  return static_cast<T>(value);
}

} // namespace

static ErrorOr<uint16_t> find_port(const char *service, int flags) {
  if (service == nullptr)
    return uint16_t(0);
  if (auto number = read_number<uint16_t>(service, UINT16_MAX))
    return *number;
  if (flags & AI_NUMERICSERV)
    return Error(EAI_NONAME);
  for (const net::Service &known : net::SERVICES)
    if (known.name == service)
      return known.port;
  return Error(EAI_SERVICE);
}

// For a program without a name: where it can listen, or itself.
static int own_addresses(Addresses &found, int flags) {
  constexpr uint8_t ANY[16] = {};
  constexpr uint8_t LOOPBACK_V4[4] = {127, 0, 0, 1};
  constexpr uint8_t LOOPBACK_V6[16] = {0, 0, 0, 0, 0, 0, 0, 0,
                                       0, 0, 0, 0, 0, 0, 0, 1};
  found.add(UNAOS_NET_V4, (flags & AI_PASSIVE) ? ANY : LOOPBACK_V4, 4);
  found.add(UNAOS_NET_V6, (flags & AI_PASSIVE) ? ANY : LOOPBACK_V6, 16);
  return 0;
}

static int find_addresses(const char *node, int flags, Addresses &found) {
  // The kernel only takes names, so the numbers are read here. POSIX allows all
  // that inet_addr does, but nothing after it.
  if (cpp::string_view(node).find_first_of(' ') == cpp::string_view::npos) {
    if (auto address = net::inet_addr(node)) {
      found.add(UNAOS_NET_V4, &*address, sizeof(*address));
      return 0;
    }
  }
  const cpp::string_view name(node);
  const size_t percent = name.find_first_of('%');
  char text[INET6_ADDRSTRLEN];
  const cpp::string_view before = name.substr(0, percent);
  if (before.size() < sizeof(text)) {
    inline_memcpy(text, before.data(), before.size());
    text[before.size()] = '\0';
    if (auto address = net::str_to_ipv6(text)) {
      uint32_t scope = 0;
      if (percent != cpp::string_view::npos) {
        // An interface has a number and no name here.
        auto number =
            read_number<uint32_t>(name.substr(percent + 1), UINT32_MAX);
        if (!number)
          return EAI_NONAME;
        scope = *number;
      }
      found.add(UNAOS_NET_V6, &*address, sizeof(*address), scope);
      return 0;
    }
  }
  if (flags & AI_NUMERICHOST)
    return EAI_NONAME;

  auto count = unaos_syscalls::syscall_checked<size_t>(
      SYS_NET_RESOLVE, node, name.size(), found.items, Addresses::MOST);
  if (count) {
    found.count =
        count.value() < Addresses::MOST ? count.value() : Addresses::MOST;
    return 0;
  }
  switch (count.error()) {
  case ENOENT:  // There is no such name.
  case ENODATA: // It has no address.
  case EINVAL:  // It cannot be a name.
    return EAI_NONAME;
  case EAGAIN:
  case ETIMEDOUT:
  case ENETUNREACH:
    return EAI_AGAIN;
  case ENOMEM:
    return EAI_MEMORY;
  default:
    libc_errno = count.error();
    return EAI_SYSTEM;
  }
}

// Leaves the addresses of |family|. False: there are none.
static bool keep_family(Addresses &found, int family, int flags) {
  if (family != AF_UNSPEC) {
    const uint16_t wanted = family == AF_INET ? UNAOS_NET_V4 : UNAOS_NET_V6;
    bool has_wanted = false;
    for (size_t i = 0; i < found.count; ++i)
      has_wanted |= found.items[i].family == wanted;
    const bool map = family == AF_INET6 && (flags & AI_V4MAPPED) &&
                     (!has_wanted || (flags & AI_ALL));
    size_t kept = 0;
    for (size_t i = 0; i < found.count; ++i) {
      unaos_net_addr item = found.items[i];
      if (item.family != wanted) {
        if (!map)
          continue;
        // ::ffff:1.2.3.4
        inline_memcpy(item.addr + 12, item.addr, 4);
        inline_memset(item.addr, 0, 10);
        item.addr[10] = item.addr[11] = 0xff;
        item.family = UNAOS_NET_V6;
      }
      found.items[kept++] = item;
    }
    found.count = kept;
  }
  return found.count != 0;
}

LLVM_LIBC_FUNCTION(int, getaddrinfo,
                   (const char *__restrict node, const char *__restrict service,
                    const struct addrinfo *__restrict hints,
                    struct addrinfo **__restrict result)) {
  *result = nullptr;
  int flags = 0, family = AF_UNSPEC, type = 0, protocol = 0;
  if (hints != nullptr) {
    flags = hints->ai_flags;
    family = hints->ai_family;
    type = hints->ai_socktype;
    protocol = hints->ai_protocol;
  }
  // AI_ADDRCONFIG is taken and does nothing: the kernel does not say which
  // kinds of address this machine has.
  if (flags & ~(AI_PASSIVE | AI_CANONNAME | AI_NUMERICHOST | AI_V4MAPPED |
                AI_ALL | AI_ADDRCONFIG | AI_NUMERICSERV))
    return EAI_BADFLAGS;
  if ((flags & AI_CANONNAME) && node == nullptr)
    return EAI_BADFLAGS;
  if (family != AF_UNSPEC && family != AF_INET && family != AF_INET6)
    return EAI_FAMILY;
  if (node == nullptr && service == nullptr)
    return EAI_NONAME;

  struct Kind {
    int type;
    int protocol;
  };
  constexpr Kind KINDS[] = {{SOCK_STREAM, IPPROTO_TCP},
                            {SOCK_DGRAM, IPPROTO_UDP}};
  const auto is_wanted = [=](const Kind &kind) {
    return (type == 0 || type == kind.type) &&
           (protocol == 0 || protocol == kind.protocol);
  };
  if (!is_wanted(KINDS[0]) && !is_wanted(KINDS[1]))
    return EAI_SOCKTYPE;

  auto port = find_port(service, flags);
  if (!port)
    return port.error();

  Addresses found;
  const int error = node == nullptr ? own_addresses(found, flags)
                                    : find_addresses(node, flags, found);
  if (error != 0)
    return error;
  if (!keep_family(found, family, flags))
    return EAI_NONAME;

  struct addrinfo **end = result;
  for (size_t i = 0; i < found.count; ++i) {
    found.items[i].port = port.value();
    for (const Kind &kind : KINDS) {
      if (!is_wanted(kind))
        continue;
      // freeaddrinfo frees the two at once.
      struct Entry {
        struct addrinfo info;
        net::SocketAddress address;
      };
      auto *entry = static_cast<Entry *>(::malloc(sizeof(Entry)));
      if (entry == nullptr) {
        LIBC_NAMESPACE::freeaddrinfo(*result);
        *result = nullptr;
        return EAI_MEMORY;
      }
      entry->info = {};
      entry->info.ai_flags = flags;
      entry->info.ai_socktype = kind.type;
      entry->info.ai_protocol = kind.protocol;
      entry->info.ai_addrlen =
          net::from_net_addr(found.items[i], entry->address);
      entry->info.ai_addr = &entry->address.any;
      entry->info.ai_family = entry->address.any.sa_family;
      *end = &entry->info;
      end = &entry->info.ai_next;
    }
  }
  if (flags & AI_CANONNAME) {
    // The kernel does not tell the canonical name. This one leads to the same
    // addresses.
    const size_t size = internal::string_length(node) + 1;
    char *const name = static_cast<char *>(::malloc(size));
    if (name == nullptr) {
      LIBC_NAMESPACE::freeaddrinfo(*result);
      *result = nullptr;
      return EAI_MEMORY;
    }
    inline_memcpy(name, node, size);
    (*result)->ai_canonname = name;
  }
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
