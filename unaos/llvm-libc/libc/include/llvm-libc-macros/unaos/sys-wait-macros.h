//===-- Definition of macros from sys/wait.h ------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_MACROS_UNAOS_SYS_WAIT_MACROS_H
#define LLVM_LIBC_MACROS_UNAOS_SYS_WAIT_MACROS_H

#define WNOHANG 1
#define WUNTRACED 2

// The library builds the status from what the kernel tells about the end of a
// child: the exit code in the second byte, or a signal number in the first.
#define WEXITSTATUS(status) (((status) & 0xff00) >> 8)
#define WTERMSIG(status) ((status) & 0x7f)
#define WIFEXITED(status) (WTERMSIG(status) == 0)
#define WIFSIGNALED(status) (WTERMSIG(status) != 0)
#define WCOREDUMP(status) 0

// UnaOS does not stop and continue programs.
#define WIFSTOPPED(status) 0
#define WSTOPSIG(status) 0
#define WIFCONTINUED(status) 0

#define W_EXITCODE(ret, sig) ((ret) << 8 | (sig))

#endif // LLVM_LIBC_MACROS_UNAOS_SYS_WAIT_MACROS_H
