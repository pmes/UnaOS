//===-- Implementation of inet_pton function ------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/arpa/inet/inet_pton.h"
#include "hdr/errno_macros.h"
#include "hdr/sys_socket_macros.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/__support/macros/null_check.h"
#include "src/__support/net/address.h"
#include "src/string/memory_utils/inline_memcpy.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, inet_pton,
                   (int af, const char *__restrict src, void *__restrict dst)) {
  LIBC_CRASH_ON_NULLPTR(src);
  LIBC_CRASH_ON_NULLPTR(dst);

  if (af == AF_INET) {
    auto address = net::str_to_ipv4(src);
    if (!address)
      return 0;
    inline_memcpy(dst, &*address, sizeof(*address));
    return 1;
  }
  if (af == AF_INET6) {
    auto address = net::str_to_ipv6(src);
    if (!address)
      return 0;
    inline_memcpy(dst, &*address, sizeof(*address));
    return 1;
  }
  libc_errno = EAFNOSUPPORT;
  return -1;
}

} // namespace LIBC_NAMESPACE_DECL
