//===-- Names of services ---------------------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC_NETDB_SERVICES_H
#define LLVM_LIBC_SRC_NETDB_SERVICES_H

#include "src/__support/CPP/string_view.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {
namespace net {

struct Service {
  cpp::string_view name;
  uint16_t port;
};

// There is no /etc/services. These are the ones that programs ask for by name,
// with their numbers in IANA's list.
LIBC_INLINE_VAR constexpr Service SERVICES[] = {
    {"ftp", 21},         {"ssh", 22},    {"telnet", 23}, {"smtp", 25},
    {"domain", 53},      {"http", 80},   {"pop3", 110},  {"ntp", 123},
    {"imap", 143},       {"ldap", 389},  {"https", 443}, {"submissions", 465},
    {"submission", 587}, {"ldaps", 636}, {"imaps", 993}, {"pop3s", 995},
    {"git", 9418},
};

} // namespace net
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC_NETDB_SERVICES_H
