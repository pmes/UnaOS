//===-- Implementation header of unaos_fd_from_handle -----------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC_UNISTD_UNAOS_UNAOS_FD_FROM_HANDLE_H
#define LLVM_LIBC_SRC_UNISTD_UNAOS_UNAOS_FD_FROM_HANDLE_H

#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

int unaos_fd_from_handle(unsigned long long handle);

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC_UNISTD_UNAOS_UNAOS_FD_FROM_HANDLE_H
