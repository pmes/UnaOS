//===-- Definition of macros from fcntl.h ---------------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_MACROS_UNAOS_FCNTL_MACROS_H
#define LLVM_LIBC_MACROS_UNAOS_FCNTL_MACROS_H

// File access mode flags. O_RDWR is both of the others, and there is no mode
// whose value is 0.
#define O_RDONLY 0x1
#define O_WRONLY 0x2
#define O_RDWR 0x3

// File access mode mask
#define O_ACCMODE 0x3

// File status flags
#define O_APPEND 0x4

// File creation flags
#define O_CREAT 0x8
#define O_EXCL 0x10
#define O_TRUNC 0x20

// Handled by the library. A started program gets only its three standard
// streams, so every file is close-on-exec; there are no symbolic links.
#define O_CLOEXEC 0x100
#define O_DIRECTORY 0x200
#define O_NOFOLLOW 0x400

// Not a flag of the kernel's open: set on the handle after it.
#define O_NONBLOCK 0x800

// The current folder, for openat and its kind.
#define AT_FDCWD -100

#define AT_SYMLINK_NOFOLLOW 0x100
#define AT_EACCESS 0x200
#define AT_REMOVEDIR 0x200

// Commands of fcntl.
#define F_DUPFD 0
#define F_GETFD 1
#define F_SETFD 2
#define F_GETFL 3
#define F_SETFL 4
#define F_GETLK 5
#define F_SETLK 6
#define F_SETLKW 7
#define F_DUPFD_CLOEXEC 8
#define F_OFD_GETLK 36
#define F_OFD_SETLK 37
#define F_OFD_SETLKW 38

// Close on execute for fcntl.
#define FD_CLOEXEC 1

#define F_RDLCK 0
#define F_WRLCK 1
#define F_UNLCK 2

#endif // LLVM_LIBC_MACROS_UNAOS_FCNTL_MACROS_H
