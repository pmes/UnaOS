//===-- Definition of useconds_t type ---------------------------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_TYPES_USECONDS_T_H
#define LLVM_LIBC_TYPES_USECONDS_T_H

// An unsigned type that holds 0 to 1,000,000, as on other systems.
typedef unsigned int useconds_t;

#endif // LLVM_LIBC_TYPES_USECONDS_T_H
