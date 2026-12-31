//===-- UnaOS implementation of syslog ------------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/syslog/syslog.h"
#include "src/__support/CPP/mutex.h"
#include "src/__support/common.h"
#include "src/__support/macros/config.h"
#include "src/syslog/unaos/log.h"
#include "src/syslog/vsyslog.h"
#include <stdarg.h>

namespace LIBC_NAMESPACE_DECL {

LLVM_LIBC_FUNCTION(void, syslog,
                   (int priority, const char *__restrict format, ...)) {
  va_list arguments;
  va_start(arguments, format);
  LIBC_NAMESPACE::vsyslog(priority, format, arguments);
  va_end(arguments);
}

} // namespace LIBC_NAMESPACE_DECL
