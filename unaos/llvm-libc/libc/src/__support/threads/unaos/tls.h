//===-- Thread local storage of a UnaOS program -----------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_THREADS_UNAOS_TLS_H
#define LLVM_LIBC_SRC___SUPPORT_THREADS_UNAOS_TLS_H

#include "hdr/stdint_proxy.h"
#include "hdr/types/size_t.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {
namespace internal {

// Return the size of the memory which one thread's TLS area needs.
size_t tls_area_size();

// Lay out the TLS area of a thread in |area|, which is tls_area_size() bytes of
// zeroed memory. Return the value for the thread pointer.
uintptr_t init_tls_area(void *area);

} // namespace internal
} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_THREADS_UNAOS_TLS_H
