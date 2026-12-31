//===-- UnaOS implementation of openlog -----------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/syslog/openlog.h"
#include "src/__support/CPP/mutex.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"
#include "src/syslog/unaos/log.h"

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(void, openlog,
                   (const char *name, int options,
                    [[maybe_unused]] int facility)) {
  cpp::lock_guard lock(syslog_state.mutex);
  syslog_state.name = name;
  syslog_state.options = options;
}

} // namespace LIBC_NAMESPACE_DECL
