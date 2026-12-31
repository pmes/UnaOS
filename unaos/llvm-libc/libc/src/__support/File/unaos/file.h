//===-- UnaOS specialization of the File data structure ---------*- C++ -*-===//
//
// Part of the LLVM Project, under the Apache License v2.0 with LLVM Exceptions.
// See https://llvm.org/LICENSE.txt for license information.
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
//
//===----------------------------------------------------------------------===//

#ifndef LLVM_LIBC_SRC___SUPPORT_FILE_UNAOS_FILE_H
#define LLVM_LIBC_SRC___SUPPORT_FILE_UNAOS_FILE_H

#include "hdr/types/off_t.h"
#include "src/__support/File/file.h"
#include "src/__support/error_or.h"
#include "src/__support/macros/config.h"

namespace LIBC_NAMESPACE_DECL {

FileIOResult unaos_file_write(File *, const void *, size_t);
FileIOResult unaos_file_read(File *, void *, size_t);
ErrorOr<off_t> unaos_file_seek(File *, off_t, int);
int unaos_file_close(File *);

class UnaOSFile : public File {
  int fd;

public:
  constexpr UnaOSFile(int file_descriptor, uint8_t *buffer, size_t buffer_size,
                      int buffer_mode, bool owned, File::ModeFlags modeflags)
      : File(&unaos_file_write, &unaos_file_read, &unaos_file_seek,
             &unaos_file_close, buffer, buffer_size, buffer_mode, owned,
             modeflags),
        fd(file_descriptor) {}

  int get_fd() const { return fd; }
};

// Create a File object and associate it with a fd.
ErrorOr<UnaOSFile *> create_file_from_fd(int fd, const char *mode);

} // namespace LIBC_NAMESPACE_DECL

#endif // LLVM_LIBC_SRC___SUPPORT_FILE_UNAOS_FILE_H
