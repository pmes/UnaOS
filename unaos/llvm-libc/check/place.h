/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* Where a check writes. A program may write only under the home of the user
 * who is signed in. With nobody signed in there is no home and no such place:
 * then what needs a file says NOT RUN, and that is not a FAIL.
 */
#ifndef CHECK_PLACE_H
#define CHECK_PLACE_H

#include <errno.h>
#include <pwd.h>
#include <stdio.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <unistd.h>

static int place_is_free(const char *path, const char *ending) {
  char whole[1100];
  struct stat status;
  snprintf(whole, sizeof(whole), "%s%s", path, ending);
  return lstat(whole, &status) == -1 && errno == ENOENT;
}

/* A path in the home which nothing has, neither as it is nor with |ending|
 * behind it. NULL: nobody is signed in. */
static const char *place(const char *name, const char *ending) {
  static char path[1024];
  const uid_t uid = getuid();
  if (uid == (uid_t)-1)
    return NULL;
  const struct passwd *user = getpwuid(uid);
  if (user == NULL) {
    /* A fault. The current folder, and each line tells how it went. */
    printf("      user %u is signed in, but getpwuid finds no home\n", uid);
    return name;
  }
  for (int i = 0; i < 1000; ++i) {
    snprintf(path, sizeof(path), "%s/%s-%d-%d", user->pw_dir, name,
             (int)getpid(), i);
    if (place_is_free(path, "") && place_is_free(path, ending))
      break;
  }
  errno = 0;
  return path;
}

#define NO_PLACE "nobody is signed in, so no folder may be written to"

#endif /* CHECK_PLACE_H */
