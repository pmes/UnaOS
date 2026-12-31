//===-- Implementation header of strerror_r ---------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC_STRING_UNAOS_STRERROR_R_H
#define LLVM_LIBC_SRC_STRING_UNAOS_STRERROR_R_H

#include "hdr/types/size_t.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

// The function of POSIX: always writes the buffer.
int strerror_r(int err_num, char *buf, size_t buflen);

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC_STRING_UNAOS_STRERROR_R_H
