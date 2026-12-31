/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* File descriptors and the kernel's handles, for a program in which C and
 * another language share an open file or a socket. */
#ifndef _UNAOS_IO_H
#define _UNAOS_IO_H

/* A descriptor IS the kernel's handle: the same number in the same table, for
 * files, folders, pipes, sockets and the console. socket(), open() and Rust's
 * std get the lowest free number, and the kernel gives none above 1023.
 *
 * So these only change the type. Nothing is copied, opened or closed, and it
 * still has one owner: either close() or the other language's owner closes it,
 * once. After that both numbers are stale, and the next open() may get them. To
 * have two owners, dup() it first.
 *
 * What is set on it is seen by both. O_NONBLOCK belongs to the one handle: a
 * copy from dup() starts without it.
 *
 * 0, 1 and 2 are the standard input, output and error output for both. No
 * language closes them at the end. Each has its own buffer for them: fflush()
 * before the other one writes, if the order matters. */

#ifdef __cplusplus
extern "C" {
#endif

/* The descriptor of a handle. -1 and EBADF for a number that no descriptor can
 * be, such as UNAOS_HANDLE_NULL. It does not ask whether the handle is open. */
int unaos_fd_from_handle(unsigned long long handle);

/* The handle of a descriptor. UNAOS_HANDLE_NULL and EBADF for a negative one. */
unsigned long long unaos_handle_from_fd(int fd);

#ifdef __cplusplus
}
#endif

#endif /* _UNAOS_IO_H */
