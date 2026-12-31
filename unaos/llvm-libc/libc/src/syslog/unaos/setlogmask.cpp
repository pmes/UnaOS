//===-- UnaOS implementation of setlogmask --------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/syslog/setlogmask.h"
#include "src/__support/CPP/mutex.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"
#include "src/syslog/unaos/log.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(int, setlogmask, (int mask)) {
  cpp::lock_guard lock(syslog_state.mutex);
  const int old = syslog_state.mask;
  if (mask != 0)
    syslog_state.mask = mask;
  return old;
}

} // namespace LIBC_NAMESPACE_DECL
