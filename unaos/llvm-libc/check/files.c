/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* Files by a name in an open folder, times, modes and a volume's sizes, on
 * LLVM's C library. As hello.c: PASS or FAIL, and the number of FAIL lines is
 * the exit code. A line that fails with ENOSYS names a call that the kernel
 * does not have yet.
 *
 *   files.ELF [a folder it may make and remove; else a new one in the home]
 *
 * All of it writes: with nobody signed in none of it is run. See place.h.
 */
#include "place.h"

#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <sys/time.h>
#include <unistd.h>

static int failed;

static void check(const char *name, int right) {
  if (right) {
    printf("PASS  %s\n", name);
  } else {
    printf("FAIL  %s (errno %d: %s)\n", name, errno, strerror(errno));
    ++failed;
  }
  errno = 0;
}

static int fails(int result, int error) {
  return result == -1 && errno == error;
}

static int holds(int fd, const char *text) {
  char buf[32] = {0};
  return fd >= 0 && read(fd, buf, sizeof(buf) - 1) == (ssize_t)strlen(text) &&
         strcmp(buf, text) == 0 && close(fd) == 0;
}

static int make(int folder, const char *name, const char *text) {
  const int fd = openat(folder, name, O_WRONLY | O_CREAT | O_TRUNC, 0666);
  return fd >= 0 && write(fd, text, strlen(text)) == (ssize_t)strlen(text) &&
         close(fd) == 0;
}

/* The names in a folder, without "." and "..". */
static int count(int folder, const char *name) {
  const int fd = openat(folder, name, O_RDONLY | O_DIRECTORY | O_NOFOLLOW);
  DIR *dir = fd < 0 ? NULL : fdopendir(fd);
  if (dir == NULL)
    return -1;
  int n = 0;
  for (struct dirent *entry; (entry = readdir(dir)) != NULL;)
    n += strcmp(entry->d_name, ".") != 0 && strcmp(entry->d_name, "..") != 0;
  return closedir(dir) == 0 ? n : -1;
}

static int size_in(int folder, const char *name) {
  struct stat st;
  return fstatat(folder, name, &st, AT_SYMLINK_NOFOLLOW) == 0 ? (int)st.st_size
                                                              : -1;
}

int main(int argc, char **argv) {
  const char *path = argc > 1 ? argv[1] : place("files-c", "-moved");
  if (path == NULL) {
    printf("NOT RUN  files: %s\n", NO_PLACE);
    return 0;
  }
  char moved[PATH_MAX], file[PATH_MAX];
  snprintf(moved, sizeof(moved), "%s-moved", path);
  snprintf(file, sizeof(file), "%s/one", path);

  check("mkdir", mkdir(path, 0777) == 0);
  const int folder = open(path, O_RDONLY | O_DIRECTORY);
  check("open a folder", folder >= 0);
  if (folder < 0)
    return failed;

  check("openat makes a file", make(folder, "one", "first"));
  check("it is in the folder", holds(open(file, O_RDONLY), "first"));
  check("openat reads it", holds(openat(folder, "./one", O_RDONLY), "first"));
  check(
      "openat with O_CREAT and O_EXCL: EEXIST",
      fails(openat(folder, "one", O_WRONLY | O_CREAT | O_EXCL, 0666), EEXIST));
  check("openat, no such file: ENOENT",
        fails(openat(folder, "none", O_RDONLY), ENOENT));
  check("openat a file as a folder: ENOTDIR",
        fails(openat(folder, "one", O_RDONLY | O_DIRECTORY), ENOTDIR));
  check("openat above the folder: ENOTSUP",
        fails(openat(folder, "../one", O_RDONLY), ENOTSUP));
  const int no_folder = open(file, O_RDONLY);
  check("openat from a file: ENOTDIR",
        fails(openat(no_folder, "one", O_RDONLY), ENOTDIR));
  close(no_folder);
  check("openat from the current folder",
        holds(openat(AT_FDCWD, file, O_RDONLY), "first"));

  check("mkdirat", mkdirat(folder, "in", 0777) == 0);
  check("mkdirat again: EEXIST", fails(mkdirat(folder, "in", 0777), EEXIST));
  check("openat, a name of two parts", make(folder, "in/two", "second"));
  check("fstatat", size_in(folder, "in/two") == 6);
  struct stat st;
  check("fstatat of a folder",
        fstatat(folder, "in", &st, 0) == 0 && S_ISDIR(st.st_mode));
  check("fstatat of the folder itself",
        fstatat(folder, ".", &st, 0) == 0 && S_ISDIR(st.st_mode));
  check("fdopendir and readdir", count(folder, "in") == 1);

  const int in = openat(folder, "in", O_RDONLY | O_DIRECTORY);
  check("renameat to another folder", renameat(folder, "one", in, "one") == 0 &&
                                          size_in(in, "one") == 5 &&
                                          size_in(folder, "one") == -1);
  check("renameat onto a file",
        renameat(in, "one", in, "two") == 0 && size_in(in, "two") == 5);
  check("the folder is renamed, its handle still means it",
        rename(path, moved) == 0 && size_in(folder, "in/two") == 5 &&
            make(folder, "three", "third"));
  const int again = openat(folder, ".", O_RDONLY | O_DIRECTORY);
  check("openat of the folder itself: a second handle",
        again >= 0 && again != folder && size_in(again, "three") == 5);
  close(again);
  const int file_fd = openat(folder, "three", O_RDONLY);
  check("fstatat of \".\" from a file: ENOTDIR",
        fails(fstatat(file_fd, ".", &st, 0), ENOTDIR));
  close(file_fd);

  struct timespec times[2] = {{0, UTIME_OMIT}, {1000000000, 0}};
  check("utimensat", utimensat(folder, "three", times, 0) == 0 &&
                         fstatat(folder, "three", &st, 0) == 0 &&
                         st.st_mtim.tv_sec == 1000000000);
  times[1].tv_sec = 1200000000;
  int fd = openat(folder, "three", O_RDWR | O_NONBLOCK);
  check("futimens", futimens(fd, times) == 0 && fstat(fd, &st) == 0 &&
                        st.st_mtim.tv_sec == 1200000000);
  check("O_NONBLOCK, set by openat", fcntl(fd, F_GETFL) == O_NONBLOCK);
  check("O_NONBLOCK, cleared by fcntl",
        fcntl(fd, F_SETFL, 0) == 0 && fcntl(fd, F_GETFL) == 0);
  check("fchmod to the mode it has", fchmod(fd, st.st_mode) == 0);
  check("fchmodat to another: ENOSYS",
        fails(fchmodat(folder, "three", 0600, 0), ENOSYS));
  close(fd);

  struct statvfs volume;
  check("fstatvfs", fstatvfs(folder, &volume) == 0 && volume.f_blocks > 0 &&
                        volume.f_bfree <= volume.f_blocks &&
                        volume.f_bavail <= volume.f_bfree);
  printf("      %llu of %llu bytes free, names of %lu\n",
         (unsigned long long)volume.f_bavail * volume.f_frsize,
         (unsigned long long)volume.f_blocks * volume.f_frsize,
         volume.f_namemax);
  check("statvfs", statvfs(moved, &volume) == 0 && volume.f_blocks > 0);
  check("pathconf", pathconf(moved, _PC_PATH_MAX) == PATH_MAX &&
                        fpathconf(folder, _PC_NAME_MAX) == NAME_MAX);

  check("unlinkat of a folder without AT_REMOVEDIR: EISDIR",
        fails(unlinkat(folder, "in", 0), EISDIR));
  check("unlinkat of a folder with a file in it: ENOTEMPTY",
        fails(unlinkat(folder, "in", AT_REMOVEDIR), ENOTEMPTY));
  check("unlinkat", unlinkat(in, "two", 0) == 0 && close(in) == 0 &&
                        unlinkat(folder, "in", AT_REMOVEDIR) == 0 &&
                        unlinkat(folder, "three", 0) == 0 &&
                        count(AT_FDCWD, moved) == 0);
  check("rmdir", close(folder) == 0 && rmdir(moved) == 0);
  printf("files: %d FAIL\n", failed);
  return failed;
}
