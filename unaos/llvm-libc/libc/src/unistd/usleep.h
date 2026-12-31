//===-- Implementation header of usleep -------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC_UNISTD_USLEEP_H
#define LLVM_LIBC_SRC_UNISTD_USLEEP_H

#include "include/llvm-libc-types/useconds_t.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

int usleep(useconds_t microseconds);

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC_UNISTD_USLEEP_H
