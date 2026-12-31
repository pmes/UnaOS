//===-- Implementation of gai_strerror ------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/netdb/gai_strerror.h"
#include "hdr/netdb_macros.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(const char *, gai_strerror, (int error)) {
  switch (error) {
  case 0:
    return "No error";
  case EAI_BADFLAGS:
    return "Invalid value for flags";
  case EAI_NONAME:
    return "Name or service not known";
  case EAI_AGAIN:
    return "Temporary failure in name resolution";
  case EAI_FAIL:
    return "Name resolution failed for good";
  case EAI_FAMILY:
    return "Address family not supported";
  case EAI_SOCKTYPE:
    return "Socket type not supported";
  case EAI_SERVICE:
    return "Service not known for this socket type";
  case EAI_MEMORY:
    return "Out of memory";
  case EAI_SYSTEM:
    return "System error, see errno";
  case EAI_OVERFLOW:
    return "Buffer too small";
  default:
    return "Unknown error";
  }
}

} // namespace LIBC_NAMESPACE_DECL
