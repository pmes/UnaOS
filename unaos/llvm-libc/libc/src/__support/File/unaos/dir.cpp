//===-- UnaOS implementation of the Dir helpers ---------------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "src/__support/File/dir.h"
#include "hdr/errno_macros.h"
#include "hdr/fcntl_macros.h"
#include "hdr/types/struct_dirent.h"
#include "src/__support/CPP/span.h"
#include "src/__support/OSUtil/syscall.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/close.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/open.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/stat.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"
#include "src/string/memory_utils/inline_memcpy.h"

#include <stddef.h>      // For offsetof.
#include <sys/syscall.h> // For syscall numbers.

namespace LIBC_NAMESPACE_DECL {

// The values of d_type which other systems have.
static unsigned char get_type(unsigned kind) {
  switch (kind) {
  case UNAOS_KIND_FILE:
    return 8; // DT_REG
  case UNAOS_KIND_FOLDER:
    return 4; // DT_DIR
  case UNAOS_KIND_PIPE:
    return 1; // DT_FIFO
  case UNAOS_KIND_CONSOLE:
  case UNAOS_KIND_NULL:
    return 2; // DT_CHR
  default:
    return 0; // DT_UNKNOWN
  }
}

static constexpr size_t record_size(size_t name_length) {
  constexpr size_t ALIGNMENT = alignof(struct dirent);
  return (offsetof(struct dirent, d_name) + name_length + 1 + ALIGNMENT - 1) &
         -ALIGNMENT;
}

ErrorOr<int> platform_opendir(const char *name) {
  return unaos_syscalls::open(name, O_RDONLY | O_DIRECTORY);
}

// The records of the kernel become struct dirent, which is longer: the record
// of a name of |n| bytes has record_size(n) bytes instead of 16 + n, rounded up
// to a multiple of 8. That is at most a third more, so what fits in three
// quarters of |buffer| fits in |buffer| afterwards.
ErrorOr<size_t> platform_fetch_dirents(int fd, cpp::span<uint8_t> buffer) {
  constexpr size_t ENTRIES_SIZE = 3072;
  alignas(unaos_list_entry) uint8_t entries[ENTRIES_SIZE];
  size_t entries_size = buffer.size() / 4 * 3;
  if (entries_size > ENTRIES_SIZE)
    entries_size = ENTRIES_SIZE;

  auto size = unaos_syscalls::syscall_checked<size_t>(SYS_FOLDER_LIST, fd,
                                                      entries, entries_size);
  if (!size)
    return size;

  size_t written = 0;
  for (size_t at = 0; at < size.value();) {
    const auto *entry = reinterpret_cast<unaos_list_entry *>(&entries[at]);
    const size_t reclen = record_size(entry->name_len);
    if (entry->size == 0 || written + reclen > buffer.size())
      return Error(EIO);

    auto *d = reinterpret_cast<struct dirent *>(&buffer[written]);
    d->d_ino = static_cast<ino_t>(entry->id);
    d->d_off = 0; // The kernel keeps the place.
    d->d_reclen = static_cast<unsigned short>(reclen);
    d->d_type = get_type(entry->kind);
    char *name = reinterpret_cast<char *>(&buffer[written]) +
                 offsetof(struct dirent, d_name);
    inline_memcpy(name, reinterpret_cast<const char *>(entry + 1),
                  entry->name_len);
    name[entry->name_len] = '\0';

    written += reclen;
    at += entry->size;
  }
  return written;
}

int platform_closedir(int fd) {
  auto result = unaos_syscalls::close(fd);
  return result ? 0 : result.error();
}

int platform_check_dir(int fd) {
  unaos_stat buf;
  auto result = unaos_syscalls::fstat(fd, &buf);
  if (!result)
    return result.error();
  return buf.kind == UNAOS_KIND_FOLDER ? 0 : ENOTDIR;
}

size_t platform_dir_reclen(struct dirent *d) { return d->d_reclen; }

} // namespace LIBC_NAMESPACE_DECL
