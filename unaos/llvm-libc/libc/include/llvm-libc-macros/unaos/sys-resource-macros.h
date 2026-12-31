//===-- Definition of macros from sys/resource.h --------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_MACROS_UNAOS_SYS_RESOURCE_MACROS_H
#define LLVM_LIBC_MACROS_UNAOS_SYS_RESOURCE_MACROS_H

#define RLIMIT_CPU 0
#define RLIMIT_FSIZE 1
#define RLIMIT_DATA 2
#define RLIMIT_STACK 3
#define RLIMIT_CORE 4
#define RLIMIT_NOFILE 7
#define RLIMIT_AS 9

#define RLIM_INFINITY (~0UL)

#endif // LLVM_LIBC_MACROS_UNAOS_SYS_RESOURCE_MACROS_H
