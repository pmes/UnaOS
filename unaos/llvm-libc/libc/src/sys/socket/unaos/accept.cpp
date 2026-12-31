//===-- UnaOS implementation of accept ------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/sys/socket/accept.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/sys/socket/accept4.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, accept,
                   (int sockfd, struct sockaddr *__restrict addr,
                    socklen_t *__restrict addrlen)) {
  return LIBC_NAMESPACE::accept4(sockfd, addr, addrlen, 0);
}

} // namespace LIBC_NAMESPACE_DECL
