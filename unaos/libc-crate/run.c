// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// The macros of sys/select.h, for run.rs to compare the libc crate's functions with.
#include <sys/select.h>

void c_clr(int fd, fd_set *set) { FD_CLR(fd, set); }
int c_isset(int fd, const fd_set *set) { return FD_ISSET(fd, set); }
void c_set(int fd, fd_set *set) { FD_SET(fd, set); }
void c_zero(fd_set *set) { FD_ZERO(set); }
