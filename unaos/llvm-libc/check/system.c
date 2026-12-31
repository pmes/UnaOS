/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* The user, the machine, the terminal, locks of files and the program's own
 * place, on LLVM's C library. As hello.c: PASS or FAIL, and the number of FAIL
 * lines is the exit code.
 *
 *   system.ELF [a file it may make and remove; else a new one in the home]
 */
#include "place.h"

#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <pwd.h>
#include <stdio.h>
#include <string.h>
#include <sys/auxv.h>
#include <sys/file.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <sys/utsname.h>
#include <time.h>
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

static int record_lock(int fd, int cmd, short type, off_t start, off_t len) {
  struct flock lock = {.l_type = type, .l_whence = SEEK_SET};
  lock.l_start = start;
  lock.l_len = len;
  return fcntl(fd, cmd, &lock);
}

static void files_and_locks(const char *file, uid_t uid) {
  struct stat status;
  struct winsize size;
  const int one = open(file, O_RDWR | O_CREAT | O_TRUNC, 0666);
  const int two = open(file, O_RDWR);
  check("a file, opened twice", one >= 0 && two >= 0);
  check("it is the caller's",
        fstat(one, &status) == 0 && (uid == (uid_t)-1 || status.st_uid == uid));
  check("ioctl(TIOCGWINSZ) of a file: ENOTTY",
        fails(ioctl(one, TIOCGWINSZ, &size), ENOTTY));

  check("F_SETLK, exclusive", record_lock(one, F_SETLK, F_WRLCK, 0, 0) == 0);
  check("F_SETLK of the other: EAGAIN",
        fails(record_lock(two, F_SETLK, F_WRLCK, 0, 0), EAGAIN));
  check("flock of the other: EWOULDBLOCK",
        fails(flock(two, LOCK_SH | LOCK_NB), EWOULDBLOCK));
  check("F_SETLK, unlocked", record_lock(one, F_SETLK, F_UNLCK, 0, 0) == 0);
  check("F_SETLKW and flock, both shared",
        record_lock(one, F_SETLKW, F_RDLCK, 0, 0) == 0 &&
            flock(two, LOCK_SH) == 0);
  check("F_OFD_SETLK, exclusive over it: EAGAIN",
        fails(record_lock(two, F_OFD_SETLK, F_WRLCK, 0, 0), EAGAIN));
  check("LOCK_UN", flock(one, LOCK_UN) == 0 && flock(two, LOCK_UN) == 0);
  check("a lock of 10 bytes: ENOTSUP",
        fails(record_lock(one, F_SETLK, F_WRLCK, 0, 10), ENOTSUP));
  check("flock without a kind: EINVAL", fails(flock(one, LOCK_NB), EINVAL));
  check("unlink", close(one) == 0 && close(two) == 0 && unlink(file) == 0);
}

int main(int argc, char **argv) {
  const uid_t uid = getuid();
  struct passwd entry, *user = NULL;
  char buffer[600];
  if (uid == (uid_t)-1) {
    printf("      nobody is signed in: the user is not checked\n");
  } else {
    check("getpwuid_r finds the user",
          getpwuid_r(uid, &entry, buffer, sizeof(buffer), &user) == 0 &&
              user == &entry && entry.pw_uid == uid);
    if (user != NULL) {
      printf("      uid %u, gid %u, %s, %s\n", uid, getgid(), user->pw_name,
             user->pw_dir);
      const struct passwd *same = getpwnam(user->pw_name);
      check("getpwnam finds the same",
            same != NULL && same->pw_uid == uid &&
                strcmp(same->pw_dir, user->pw_dir) == 0);
      check("the home is a folder", chdir(user->pw_dir) == 0);
    }
    check("getpwuid_r, no room: ERANGE",
          getpwuid_r(uid, &entry, buffer, 4, &user) == ERANGE && user == NULL);
  }
  check("getpwnam_r, no such user: 0 and nothing",
        getpwnam_r("no such user", &entry, buffer, sizeof(buffer), &user) ==
                0 &&
            user == NULL);
  check("sysconf(_SC_GETPW_R_SIZE_MAX) and _SC_ARG_MAX",
        sysconf(_SC_GETPW_R_SIZE_MAX) > 0 && sysconf(_SC_ARG_MAX) > 0);

  char name[256] = "";
  struct utsname machine;
  check("gethostname and uname agree",
        gethostname(name, sizeof(name)) == 0 && uname(&machine) == 0 &&
            strncmp(name, machine.nodename, sizeof(machine.nodename) - 1) == 0);
  printf("      %s, %s, %s\n", name, machine.sysname, machine.machine);
  check("gethostname, no room: ENAMETOOLONG",
        fails(gethostname(name, 1), ENAMETOOLONG));

  check("getauxval(AT_PAGESZ)",
        getauxval(AT_PAGESZ) == (unsigned long)getpagesize());
  printf("      AT_HWCAP %#lx, AT_HWCAP2 %#lx\n", getauxval(AT_HWCAP),
         getauxval(AT_HWCAP2));
  errno = 0;
  check("getauxval, nothing known: ENOENT",
        getauxval(AT_BASE) == 0 && errno == ENOENT);

  struct winsize size = {0};
  if (isatty(STDOUT_FILENO)) {
    check("ioctl(TIOCGWINSZ)",
          ioctl(STDOUT_FILENO, TIOCGWINSZ, &size) == 0 && size.ws_col > 0);
    printf("      %d columns, %d rows\n", size.ws_col, size.ws_row);
  }

  Dl_info info;
  struct stat status;
  check("dladdr finds the program's file",
        dladdr((void *)(size_t)&main, &info) != 0 &&
            stat(info.dli_fname, &status) == 0 && S_ISREG(status.st_mode) &&
            memcmp(info.dli_fbase, "\177ELF", 4) == 0);
  printf("      %s\n", info.dli_fname);
  check("dladdr of the stack: nothing", dladdr(&status, &info) == 0);

  check("umask is 0", umask(022) == 0 && umask(0) == 0);

  struct timespec before, after;
  clock_gettime(CLOCK_MONOTONIC, &before);
  const int slept = usleep(20 * 1000);
  clock_gettime(CLOCK_MONOTONIC, &after);
  check("usleep waits as long as it says",
        slept == 0 && (after.tv_sec - before.tv_sec) * 1000000000 +
                              after.tv_nsec - before.tv_nsec >=
                          20 * 1000 * 1000);
  check("sleep(0)", sleep(0) == 0);

  const char *file = argc > 1 ? argv[1] : place("system-c", "");
  if (file != NULL)
    files_and_locks(file, uid);
  else
    printf("NOT RUN  a file's user and locks: %s\n", NO_PLACE);

  printf("system: %d FAIL\n", failed);
  return failed;
}
