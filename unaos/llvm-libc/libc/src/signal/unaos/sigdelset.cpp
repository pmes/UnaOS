//===-- UnaOS implementation of sigdelset ---------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/signal/sigdelset.h"
#include "hdr/errno_macros.h"
#include "src/__support/common.h"
#include "src/__support/libc_errno.h"
#include "src/__support/macros/config.h"
#include "src/signal/unaos/sigset_utils.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, sigdelset, (sigset_t * set, int signum)) {
  if (set == nullptr || !internal::is_signal(signum)) {
    libc_errno = EINVAL;
    return -1;
  }
  internal::sigset_word(*set, signum) &= ~internal::sigset_bit(signum);
  return 0;
}

} // namespace LIBC_NAMESPACE_DECL
