//===-- Properties of a UnaOS application -----------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_CONFIG_UNAOS_APP_H
#define LLVM_LIBC_CONFIG_UNAOS_APP_H

#include "hdr/stdint_proxy.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

// Data structure which captures properties of a UnaOS application.
struct AppProperties {
  // Environment data.
  uintptr_t *env_ptr = nullptr;

  // The last component of the first argument.
  const char *program_name = "";
};

[[gnu::weak]] extern AppProperties app;

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_CONFIG_UNAOS_APP_H
