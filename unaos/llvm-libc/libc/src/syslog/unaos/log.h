//===-- What the functions of syslog.h share --------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC_SYSLOG_UNAOS_LOG_H
#define LLVM_LIBC_SRC_SYSLOG_UNAOS_LOG_H

#include "src/__support/macros/config.h"
#include "src/__support/threads/mutex.h"

namespace LIBC_NAMESPACE_DECL {

// There is no logger to talk to: a message is a line on the standard error
// output. So the options that say how to talk to a logger change nothing.
struct Log {
  Mutex mutex;
  const char *name; // The caller's string, as POSIX has it.
  int options;
  int mask;
};

extern Log syslog_state;

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC_SYSLOG_UNAOS_LOG_H
