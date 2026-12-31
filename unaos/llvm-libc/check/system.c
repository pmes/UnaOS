/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* The user, the machine, the terminal, timed waits, locks of files and the
 * program's own place, on LLVM's C library. As hello.c: PASS or FAIL, and the
 * number of FAIL lines is the exit code.
 *
 *   system.ELF [a file it may make and remove; else a new one in the home]
 */
#include "place.h"

#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <math.h>
#include <pthread.h>
#include <pwd.h>
#include <stdio.h>
#include <string.h>
#include <sys/auxv.h>
#include <sys/file.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <sys/utsname.h>
#include <time.h>
#include <syslog.h>
#include <unaos/io.h>
#include <unaos/time.h>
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

/* 20 ms from now. */
static struct timespec soon(clockid_t clock) {
  struct timespec time;
  clock_gettime(clock, &time);
  time.tv_nsec += 20 * 1000 * 1000;
  if (time.tv_nsec >= 1000000000) {
    time.tv_nsec -= 1000000000;
    ++time.tv_sec;
  }
  return time;
}

static int before(const struct timespec *a, const struct timespec *b) {
  return a->tv_sec < b->tv_sec ||
         (a->tv_sec == b->tv_sec && a->tv_nsec < b->tv_nsec);
}

static pthread_rwlock_t written = PTHREAD_RWLOCK_INITIALIZER;
static void *read_it(void *end) {
  return (void *)(size_t)pthread_rwlock_timedrdlock(&written, end);
}

/* The machine may not know the time of day. Then its clock counts from 1970,
 * and these are the same. */
static void timed_waits(void) {
  pthread_mutex_t mutex = PTHREAD_MUTEX_INITIALIZER;
  pthread_cond_t condition = PTHREAD_COND_INITIALIZER;
  struct timespec end, now;
  struct timeval same;
  const int set = unaos_wall_clock_is_set();
  check("clock_gettime, gettimeofday and time agree",
        clock_gettime(CLOCK_REALTIME, &now) == 0 &&
            gettimeofday(&same, NULL) == 0 && same.tv_sec - now.tv_sec <= 1 &&
            time(NULL) - now.tv_sec <= 1);
  printf("      the clock is %sset: %lld\n", set ? "" : "not ",
         (long long)now.tv_sec);
  check(set ? "it is after 2025" : "it began with 1970",
        set ? now.tv_sec > 1735689600 : now.tv_sec < 1000000000);

  pthread_mutex_lock(&mutex);
  end = soon(CLOCK_MONOTONIC);
  check("pthread_cond_clockwait, 20 ms",
        pthread_cond_clockwait(&condition, &mutex, CLOCK_MONOTONIC, &end) ==
                ETIMEDOUT &&
            clock_gettime(CLOCK_MONOTONIC, &now) == 0 && !before(&now, &end));
  end = soon(CLOCK_REALTIME);
  check("pthread_cond_timedwait, 20 ms",
        pthread_cond_timedwait(&condition, &mutex, &end) == ETIMEDOUT &&
            clock_gettime(CLOCK_REALTIME, &now) == 0 &&
            now.tv_sec - end.tv_sec <= 1);
  pthread_mutex_unlock(&mutex);

  pthread_t thread;
  void *result = NULL;
  end = soon(CLOCK_REALTIME);
  check("pthread_rwlock_timedrdlock, 20 ms",
        pthread_rwlock_wrlock(&written) == 0 &&
            pthread_create(&thread, NULL, read_it, &end) == 0 &&
            pthread_join(thread, &result) == 0 && (size_t)result == ETIMEDOUT);
  pthread_rwlock_unlock(&written);
}

/* A descriptor is the kernel's handle. */
static void handles(void) {
  int ends[2] = {-1, -1};
  char text[4] = "";
  check("a handle from a descriptor, and back",
        pipe(ends) == 0 &&
            unaos_handle_from_fd(ends[1]) == (unsigned long long)ends[1] &&
            unaos_fd_from_handle(unaos_handle_from_fd(ends[1])) == ends[1] &&
            unaos_handle_from_fd(STDOUT_FILENO) == 1);
  check("no handles and no descriptors",
        fails(unaos_fd_from_handle(~0ull), EBADF) &&
            fails(unaos_fd_from_handle(1ull << 32), EBADF) &&
            unaos_handle_from_fd(-1) == ~0ull && errno == EBADF);
  const int fd = unaos_fd_from_handle(unaos_handle_from_fd(ends[1]));
  check("close closes the handle, once",
        write(ends[1], "abc", 3) == 3 && close(fd) == 0 &&
            fails(close(ends[1]), EBADF) && read(ends[0], text, 4) == 3 &&
            read(ends[0], text, 4) == 0);
  close(ends[0]);
}

/* syslog goes to the standard error output: read it back through a pipe. */
static void messages(void) {
  int ends[2] = {-1, -1};
  char text[256] = "", wanted[256];
  const int old = dup(STDERR_FILENO);
  pipe(ends);
  dup2(ends[1], STDERR_FILENO);
  errno = ENOENT;
  openlog("check", LOG_PID | LOG_NDELAY, LOG_USER);
  syslog(LOG_ERR, "%s %d: %m", "number", 7);
  setlogmask(LOG_UPTO(LOG_WARNING));
  syslog(LOG_DEBUG, "nobody asked for this");
  closelog();
  syslog(LOG_WARNING, "one line\n");
  dup2(old, STDERR_FILENO);
  close(old);
  close(ends[1]);
  size_t length = 0;
  ssize_t part;
  while ((part = read(ends[0], text + length, sizeof(text) - 1 - length)) > 0)
    length += part;
  close(ends[0]);
  snprintf(wanted, sizeof(wanted), "check[%d]: number 7: %s\none line\n",
           (int)getpid(), strerror(ENOENT));
  check("syslog", strcmp(text, wanted) == 0);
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

/* The strerror_r of POSIX. The other one is in net.c. */
static void error_texts(void) {
  char text[64] = "", small[4] = "";
  int (*const posix)(int, char *, size_t) = strerror_r;
  check("strerror_r writes the buffer",
        posix(ENOENT, text, sizeof(text)) == 0 &&
            strcmp(text, "No such file or directory") == 0);
  check("strerror_r, a buffer that is too small: ERANGE",
        posix(ENOENT, small, sizeof(small)) == ERANGE &&
            strcmp(small, "No ") == 0 && posix(ENOENT, small, 0) == ERANGE);
  check("strerror_r, no known error: EINVAL",
        posix(9999, text, sizeof(text)) == EINVAL &&
            strcmp(text, "Unknown error 9999") == 0);
}

/* The exact results, rounded to nearest, from MPFR. */
static void functions_of_double(void) {
  volatile double one = 1.0, big = 711.0;
  check("sinh, cosh, tanh, erf", sinh(one) == 0x1.2cd9fc44eb982p+0 &&
                                     cosh(one) == 0x1.8b07551d9f55p+0 &&
                                     tanh(one) == 0x1.85efab514f394p-1 &&
                                     erf(one) == 0x1.af767a741088bp-1);
  check("sinh of 711: ERANGE", isinf(sinh(big)) && errno == ERANGE);
  errno = 0;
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
  timed_waits();
  handles();
  messages();
  error_texts();
  functions_of_double();

  const char *file = argc > 1 ? argv[1] : place("system-c", "");
  if (file != NULL)
    files_and_locks(file, uid);
  else
    printf("NOT RUN  a file's user and locks: %s\n", NO_PLACE);

  printf("system: %d FAIL\n", failed);
  return failed;
}
