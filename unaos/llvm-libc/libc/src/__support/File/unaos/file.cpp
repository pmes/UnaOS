//===-- Implementation of the UnaOS File data structure -------------------===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#include "file.h"

#include "hdr/errno_macros.h"
#include "hdr/fcntl_macros.h"
#include "hdr/stdio_macros.h"
#include "hdr/types/off_t.h"
#include "src/__support/CPP/new.h"
#include "src/__support/File/file.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/close.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/lseek.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/open.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/read.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/stat.h"
#include "src/__support/OSUtil/unaos/syscall_wrappers/write.h"
#include "src/__support/alloc-checker.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"
#include "src/stdio/stderr.h"
#include "src/stdio/stdin.h"
#include "src/stdio/stdout.h"

namespace LIBC_NAMESPACE_DECL {

FileIOResult unaos_file_write(File *f, const void *data, size_t size) {
  auto *file = reinterpret_cast<UnaOSFile *>(f);
  const char *bytes = static_cast<const char *>(data);
  // The kernel may take fewer bytes than it is given.
  size_t written = 0;
  while (written < size) {
    auto result =
        unaos_syscalls::write(file->get_fd(), bytes + written, size - written);
    if (!result)
      return {written, result.error()};
    if (result.value() == 0)
      return {written, EIO};
    written += static_cast<size_t>(result.value());
  }
  return written;
}

FileIOResult unaos_file_read(File *f, void *buf, size_t size) {
  auto *file = reinterpret_cast<UnaOSFile *>(f);
  auto result = unaos_syscalls::read(file->get_fd(), buf, size);
  if (!result)
    return {0, result.error()};
  return static_cast<size_t>(result.value());
}

ErrorOr<off_t> unaos_file_seek(File *f, off_t offset, int whence) {
  auto *file = reinterpret_cast<UnaOSFile *>(f);
  return unaos_syscalls::lseek(file->get_fd(), offset, whence);
}

int unaos_file_close(File *f) {
  File::remove_file(f);
  auto *file = reinterpret_cast<UnaOSFile *>(f);
  auto result = unaos_syscalls::close(file->get_fd());
  if (!result)
    return result.error();
  delete file;
  return 0;
}

// Create the File object of |fd|, with a buffer of its own.
static ErrorOr<UnaOSFile *> create_file(int fd, File::ModeFlags modeflags) {
  uint8_t *buffer;
  {
    AllocChecker ac;
    buffer = new (ac) uint8_t[File::DEFAULT_BUFFER_SIZE];
    if (!ac)
      return Error(ENOMEM);
  }
  AllocChecker ac;
  auto *file = new (ac)
      UnaOSFile(fd, buffer, File::DEFAULT_BUFFER_SIZE, _IOFBF, true, modeflags);
  if (!ac) {
    delete[] buffer;
    return Error(ENOMEM);
  }
  File::add_file(file);
  return file;
}

ErrorOr<File *> openfile(const char *path, const char *mode) {
  using ModeFlags = File::ModeFlags;
  auto modeflags = File::mode_flags(mode);
  if (modeflags == 0)
    return Error(EINVAL);

  int open_flags;
  if (modeflags & ModeFlags(File::OpenMode::APPEND))
    open_flags = O_CREAT | O_APPEND | O_WRONLY;
  else if (modeflags & ModeFlags(File::OpenMode::WRITE))
    open_flags = O_CREAT | O_TRUNC | O_WRONLY;
  else
    open_flags = O_RDONLY;
  if (modeflags & ModeFlags(File::OpenMode::PLUS))
    open_flags |= O_RDWR;

  auto fd = unaos_syscalls::open(path, open_flags);
  if (!fd)
    return Error(fd.error());

  auto file = create_file(fd.value(), modeflags);
  if (!file) {
    unaos_syscalls::close(fd.value());
    return Error(file.error());
  }
  return file.value();
}

ErrorOr<UnaOSFile *> create_file_from_fd(int fd, const char *mode) {
  using ModeFlags = File::ModeFlags;
  ModeFlags modeflags = File::mode_flags(mode);
  if (modeflags == 0)
    return Error(EINVAL);

  // The kernel tells whether |fd| is open, but not how it was opened. A mode
  // which does not fit shows as an error of the first read or write.
  unaos_stat buf;
  auto result = unaos_syscalls::fstat(fd, &buf);
  if (!result)
    return Error(result.error());

  auto file = create_file(fd, modeflags);
  if (!file)
    return file;
  if (modeflags & ModeFlags(File::OpenMode::APPEND)) {
    // Only a file has an end to go to.
    if (buf.kind == UNAOS_KIND_FILE)
      file.value()->seek(0, SEEK_END);
  }
  return file;
}

int get_fileno(File *f) {
  auto *file = reinterpret_cast<UnaOSFile *>(f);
  return file->get_fd();
}

// Called by exit().
extern "C" void __llvm_libc_flush_streams() {
  // The standard streams are not in the list of open files.
  ::FILE *const standard[] = {stdin, stdout, stderr};
  for (::FILE *stream : standard)
    reinterpret_cast<File *>(stream)->flush();

  File::lock_list();
  for (File *f = File::get_first_file(); f != nullptr; f = f->get_next())
    f->flush();
  File::unlock_list();
}

} // namespace LIBC_NAMESPACE_DECL
