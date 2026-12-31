/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* The UnaOS system call interface, for C: numbers, flags and memory layouts.
 *
 * x86_64: the number in rax, the arguments in rdi, rsi, rdx and r10, then
 * `syscall`. The answer is in rax: zero or more for success, a negated errno
 * for failure. The kernel gives rdi, rsi, rdx, r8, r9 and r10 back as zero and
 * the instruction itself takes rcx and r11.
 *
 * aarch64: the number in x8, the arguments in x0 to x3, then `svc #0`. The
 * answer is in x0. The kernel gives every other register back as it was.
 */
#ifndef _UNAOS_SYSCALL_H
#define _UNAOS_SYSCALL_H

/* The console, time, chance, the user. */
#define SYS_WRITE 1
#define SYS_EXIT 2 /* (code): ends the program, with every thread of it */
#define SYS_YIELD 4
#define SYS_SLEEP_MS 5
#define SYS_GETRANDOM 56 /* (buf, len): at most UNAOS_GETRANDOM_MAX bytes */
#define UNAOS_GETRANDOM_MAX 256
#define SYS_WHOAMI 61 /* (buf, len) -> bytes: the struct, name, home */
struct unaos_whoami {
  unsigned uid;
  unsigned gid;
  unsigned short name_len;
  unsigned short home_len;
  unsigned reserved;
};
#define UNAOS_WHOAMI_MAX 526
#define SYS_TIME 63 /* () -> seconds since 1970, EAGAIN if never set */
/* SYS_WALL_TIME, below, is the better one. */
#define SYS_KILL 72 /* (pid) */

/* Children. */
#define SYS_WAIT_PID 82 /* (pid, struct unaos_wait_status *, flags) */
#define UNAOS_WAIT_NOHANG 1
#define UNAOS_WAIT_EXITED 0
#define UNAOS_WAIT_KILLED 1
#define UNAOS_WAIT_FAULTED 2
struct unaos_wait_status {
  unsigned kind;
  unsigned rsv;
  unsigned long long code;
};
#define SYS_SPAWN_REQ 83 /* (struct unaos_spawn_req *, size) -> pid */
struct unaos_spawn_arg {
  unsigned long long ptr;
  unsigned long long len;
};
struct unaos_spawn_req {
  struct unaos_spawn_arg path;
  unsigned long long args; /* struct unaos_spawn_arg[args_len] */
  unsigned long long args_len;
  unsigned long long env; /* struct unaos_spawn_arg[env_len], NAME=value */
  unsigned long long env_len;
  struct unaos_spawn_arg cwd;
  unsigned long long stdio[3];
};
#define UNAOS_HANDLE_NULL (~0ull)
#define SYS_PIPE 84 /* (unsigned long long[2]): read end, write end */
#define SYS_POLL 89 /* (struct unaos_poll_item *, count, timeout ns) */
struct unaos_poll_item {
  unsigned long long handle;
  unsigned want;
  unsigned ready;
};
#define UNAOS_POLL_READ 1
#define UNAOS_POLL_WRITE 2
#define UNAOS_POLL_END 4 /* the other end is closed; told unasked */

/* Threads. */
#define SYS_THREAD_EXIT 22
#define SYS_THREAD_JOIN 23 /* (handle): back when its memory is unmapped */
#define SYS_FUTEX 26       /* (word, UNAOS_FUTEX_WAKE, count) -> woken */
#define UNAOS_FUTEX_WAKE 1
#define SYS_THREAD_PTR 90 /* (op, value): the thread pointer, FS base */
#define UNAOS_THREAD_PTR_GET 0
#define UNAOS_THREAD_PTR_SET 1
#define SYS_THREAD_START                                                       \
  91 /* (struct unaos_thread_start *, size) -> handle                          \
      */
struct unaos_thread_start {
  unsigned long long entry;
  unsigned long long stack; /* its upper end */
  unsigned long long arg;   /* in rdi at entry */
  unsigned long long thread_pointer;
  unsigned long long map; /* unmapped by the kernel after the thread */
  unsigned long long map_len;
  unsigned long long flags; /* 0 */
};
#define SYS_FUTEX_WAIT_FOR 92 /* (word, expected, timeout ns) */
#define UNAOS_NO_TIMEOUT (~0ull)
#define SYS_THREAD_DETACH 93 /* (handle) */

#define SYS_QUERY_NUM 94 /* (what) */
#define UNAOS_NUM_CPUS 0
#define UNAOS_NUM_CLOCK 1 /* nanoseconds since boot */
#define UNAOS_NUM_PID 2
#define UNAOS_NUM_THREAD 3 /* the calling thread's own id */
/* aarch64: which instructions the processor has, numbered as in Linux. Only
 * -4095 to -1 is an error. */
#define UNAOS_NUM_HWCAP 4
#define UNAOS_NUM_HWCAP2 5

#define SYS_CONSOLE_SIZE 88 /* (handle) -> columns, and rows << 32 */
#define SYS_HOST_NAME 99    /* (buf, len) -> the whole length */
#define UNAOS_HOST_NAME_MAX 253

/* All words and variables of a new program, each with its zero byte. */
#define UNAOS_SPAWN_WORDS_MAX (2 << 20)

/* Memory. */
#define SYS_MAP 95      /* (0, len, prot) -> zeroed pages */
#define SYS_UNMAP 96    /* (addr, len) */
#define SYS_PROTECT 97  /* (addr, len, prot) */
#define SYS_MAP_FILE 98 /* (handle, offset, len, prot) -> address */
#define UNAOS_PROT_NONE 0
#define UNAOS_PROT_READ 1
#define UNAOS_PROT_WRITE 2

/* Files and folders. A path is UTF-8, from `/`, and has no empty, `.` or `..`
 * part. There are no links. */
#define UNAOS_PATH_MAX 4096
#define SYS_FILE_OPEN 100 /* (path, len, flags) -> handle, the lowest free */
#define UNAOS_OPEN_READ 1
#define UNAOS_OPEN_WRITE 2
#define UNAOS_OPEN_APPEND 4
#define UNAOS_OPEN_CREATE 8
#define UNAOS_OPEN_CREATE_NEW 16
#define UNAOS_OPEN_TRUNCATE 32
#define SYS_FILE_READ 101  /* (handle, buf, len, offset) */
#define SYS_FILE_WRITE 102 /* (handle, buf, len, offset) */
#define UNAOS_AT_POSITION (~0ull)
#define UNAOS_IO_MAX 0x100000 /* the most bytes of one read or write */
#define SYS_FILE_SEEK 103     /* (handle, offset, from) */
#define UNAOS_SEEK_START 0
#define UNAOS_SEEK_CURRENT 1
#define UNAOS_SEEK_END 2
#define SYS_FILE_STAT 104 /* (handle, struct unaos_stat *, size) */
#define SYS_PATH_STAT 105 /* (path, len, struct unaos_stat *, size) */
struct unaos_stat {
  unsigned kind;
  unsigned flags; /* which of the numbers below are known */
  unsigned long long size;
  unsigned long long id;
  unsigned long long modified; /* seconds since 1970 */
  unsigned long long volume;
  unsigned long long created;
  unsigned long long accessed;
  unsigned modified_ns;
  unsigned created_ns;
  unsigned accessed_ns;
  unsigned reserved;
};
#define UNAOS_KIND_FILE 0
#define UNAOS_KIND_FOLDER 1
#define UNAOS_KIND_PIPE 2
#define UNAOS_KIND_CONSOLE 3
#define UNAOS_KIND_NULL 4
#define UNAOS_STAT_HAS_ID 1
#define UNAOS_STAT_HAS_MODIFIED 2
#define UNAOS_STAT_HAS_CREATED 4
#define UNAOS_STAT_HAS_ACCESSED 8
#define UNAOS_STAT_HAS_OWNER 16 /* the next one says something */
#define UNAOS_STAT_OWNED 32     /* the caller's user owns it */
#define SYS_FILE_SET_LEN 106    /* (handle, len) */
#define SYS_FILE_SYNC 107  /* (handle) -> 0, or 1: sent, the disk cannot say */
#define SYS_FILE_CLOSE 108 /* (handle) */
#define SYS_FILE_DUP 109   /* (handle, the number wanted) -> handle */
#define UNAOS_ANY_HANDLE (~0ull)
#define SYS_FOLDER_LIST 110 /* (handle, buf, len) */
struct unaos_list_entry {
  unsigned long long id;
  unsigned short size; /* from this record to the next */
  unsigned short name_len;
  unsigned kind;
  /* the name follows, not ended by a zero byte */
};
#define UNAOS_LIST_MIN 1024   /* a buffer which always takes the next record */
#define SYS_FOLDER_MAKE 111   /* (path, len) */
#define SYS_FOLDER_REMOVE 112 /* (path, len) */
#define SYS_PATH_RENAME 113   /* (from, len, to, len) */
#define SYS_PATH_REMOVE 114   /* (path, len) */
#define SYS_CWD_GET 115       /* (buf, len) -> the whole length */
#define SYS_CWD_SET 116       /* (path, len) */
#define SYS_FILE_LOCK 118     /* (handle, UNAOS_LOCK_*): all of the file */
#define UNAOS_LOCK_SHARED 1
#define UNAOS_LOCK_EXCLUSIVE 2
#define UNAOS_LOCK_TRY_SHARED 3
#define UNAOS_LOCK_TRY_EXCLUSIVE 4
#define UNAOS_LOCK_UNLOCK 5
#define SYS_FILE_SET_TIMES 119 /* (handle, struct unaos_times *, size) */
struct unaos_times {
  unsigned flags; /* which to set: UNAOS_STAT_HAS_MODIFIED, _ACCESSED */
  unsigned reserved;
  unsigned long long modified; /* seconds since 1970 */
  unsigned long long accessed;
  unsigned modified_ns;
  unsigned accessed_ns;
};

#define SYS_FILE_FLAGS                                                         \
  120 /* (handle, which to change, value) -> the old ones                      \
       */
#define UNAOS_FLAG_NOWAIT 1 /* the handle's own; files never wait */

/* Sockets. A socket is a handle: SYS_FILE_READ and _WRITE at UNAOS_AT_POSITION,
 * _CLOSE, _DUPLICATE, _FLAGS and SYS_POLL are for it too. */
struct unaos_net_addr {
  unsigned short family; /* 0 is no address */
  unsigned short port;
  unsigned flow;
  unsigned char addr[16]; /* as it is written; IPv4 is the first four */
  unsigned scope;         /* the interface of a link-local IPv6 address, or 0 */
  unsigned reserved;
};
#define UNAOS_NET_V4 4
#define UNAOS_NET_V6 6
struct unaos_net_msg {
  unsigned long long buf;
  unsigned long long len;
  unsigned flags;
  unsigned got;               /* written by SYS_NET_RECV */
  struct unaos_net_addr addr; /* to whom, or who sent it; 0: the peer */
};
#define UNAOS_NET_PEEK 1   /* flags: leave it there */
#define UNAOS_NET_NOWAIT 2 /* flags: this once */
#define UNAOS_NET_CUT 1    /* got: the datagram was longer; the rest is gone */
struct unaos_net_group {
  struct unaos_net_addr group;
  struct unaos_net_addr iface; /* IPv4: its address. IPv6: scope. 0: any */
};
#define SYS_NET_SOCKET 121 /* (UNAOS_NET_V*, UNAOS_NET_STREAM) -> handle */
#define UNAOS_NET_STREAM 1
#define UNAOS_NET_DATAGRAM 2
#define SYS_NET_BIND 122     /* (handle, struct unaos_net_addr *, size) */
#define SYS_NET_CONNECT 123  /* (handle, struct unaos_net_addr *, size) */
#define SYS_NET_LISTEN 124   /* (handle, backlog) */
#define SYS_NET_ACCEPT 125   /* (handle, struct unaos_net_addr *, size) */
#define SYS_NET_SEND 126     /* (handle, struct unaos_net_msg *, size) */
#define SYS_NET_RECV 127     /* (handle, struct unaos_net_msg *, size) */
#define SYS_NET_SHUTDOWN 128 /* (handle, 1 reading, 2 writing, 3 both) */
#define SYS_NET_ADDR 129 /* (handle, which, struct unaos_net_addr *, size) */
#define UNAOS_NET_OWN 0
#define UNAOS_NET_PEER 1
#define SYS_NET_OPTION 130    /* (handle, option, 1 to set, value) -> value */
#define UNAOS_NET_OPT_ERROR 1 /* asking clears it */
#define UNAOS_NET_OPT_FAMILY 2
#define UNAOS_NET_OPT_KIND 3
#define UNAOS_NET_OPT_LISTENING 4
#define UNAOS_NET_OPT_READABLE 5     /* bytes */
#define UNAOS_NET_OPT_READ_TIMEOUT 6 /* nanoseconds, 0 for none */
#define UNAOS_NET_OPT_WRITE_TIMEOUT 7
#define UNAOS_NET_OPT_NODELAY 8
#define UNAOS_NET_OPT_LINGER 9 /* milliseconds */
#define UNAOS_NET_LINGER_OFF 0xffffffffll
#define UNAOS_NET_OPT_KEEPALIVE 10
#define UNAOS_NET_OPT_KEEP_IDLE 11 /* seconds */
#define UNAOS_NET_OPT_KEEP_EVERY 12
#define UNAOS_NET_OPT_KEEP_COUNT 13
#define UNAOS_NET_OPT_TTL_V4 14
#define UNAOS_NET_OPT_HOPS_V6 15
#define UNAOS_NET_OPT_ONLY_V6 16
#define UNAOS_NET_OPT_BROADCAST 17
#define UNAOS_NET_OPT_GROUP_LOOP_V4 18
#define UNAOS_NET_OPT_GROUP_TTL_V4 19
#define UNAOS_NET_OPT_GROUP_IFACE_V4 20 /* its address as a number */
#define UNAOS_NET_OPT_GROUP_LOOP_V6 21
#define UNAOS_NET_OPT_GROUP_HOPS_V6 22
#define UNAOS_NET_OPT_GROUP_IFACE_V6 23 /* its number */
#define UNAOS_NET_OPT_SHARE_PORT 24
#define UNAOS_NET_OPT_RECV_SIZE 25
#define UNAOS_NET_OPT_SEND_SIZE 26
#define UNAOS_NET_OPT_TOS_V4 27
#define SYS_NET_GROUP 131 /* (handle, 1 join 2 leave, struct *, size) */
#define SYS_NET_RESOLVE                                                        \
  132 /* (name, len, struct unaos_net_addr *, count) -> how many it has */

#define SYS_WALL_TIME 147 /* (struct unaos_wall_time *, size) */
struct unaos_wall_time {
  unsigned long long secs; /* since 1970, UTC */
  unsigned nanos;
  unsigned flags;
};
/* Nothing has set the clock since the machine started. Then the time is 1970
 * and how long it has been running. When it is set, it jumps, once. */
#define UNAOS_WALL_NOT_SET 1

/* Names in a folder: |folder| is a handle, and means the folder however it is
 * renamed. A name has one or more parts, no empty, `.` or `..` one, and no `/`
 * before it. A length of 0 is the folder itself, for the first two. */
#define SYS_FILE_OPEN_AT 140   /* (folder, name, len, flags) -> handle */
#define SYS_STAT_AT 141        /* (folder, name, len, struct unaos_stat *) */
#define SYS_REMOVE_AT 142      /* (folder, name, len, what) */
#define UNAOS_REMOVE_FILE 0    /* as SYS_PATH_REMOVE */
#define UNAOS_REMOVE_FOLDER 1  /* as SYS_FOLDER_REMOVE */
#define SYS_FOLDER_MAKE_AT 143 /* (folder, name, len) */
#define SYS_RENAME_AT 144      /* (struct unaos_rename_req *, size) */
struct unaos_rename_req {
  unsigned long long from_folder;
  unsigned long long from_ptr;
  unsigned long long from_len;
  unsigned long long to_folder;
  unsigned long long to_ptr;
  unsigned long long to_len;
  unsigned flags;
  unsigned reserved;
};
#define UNAOS_RENAME_NO_REPLACE 1

#define SYS_VOLUME_STAT 145 /* (handle, struct unaos_volume_stat *, size) */
struct unaos_volume_stat {
  unsigned long long total; /* bytes, as the next two */
  unsigned long long free;
  unsigned long long available; /* what this caller may still take */
  unsigned long long volume;    /* as in struct unaos_stat */
  unsigned long long files_total;
  unsigned long long files_free;
  unsigned block;    /* bytes */
  unsigned name_max; /* the longest name, in bytes */
  unsigned flags;
  unsigned reserved;
};
#define UNAOS_VOLUME_READ_ONLY 1
#define UNAOS_VOLUME_HAS_FILES 2 /* the two files_ numbers are known */

/* What the program was started with. */
#define SYS_START_INFO 117   /* (what, buf, len) -> the whole length */
#define UNAOS_START_ENV 0    /* each NAME=value, ended by a zero byte */
#define UNAOS_START_FOLDER 1 /* the folder it was started in */
#define UNAOS_START_EXE 2    /* the program's own path */
#define UNAOS_START_ARGS 3   /* its words, each ended by a zero byte */

/* The arguments page, mapped in every program: this, then argc pointers and a
 * null pointer, then the strings. */
struct unaos_args_page {
  unsigned magic;
  unsigned argc;
  unsigned long long window;
  char *argv[];
};
/* The page takes no more words than this. */
#define UNAOS_ARGS_MAX 32
#define UNAOS_ARGS_MAGIC 0x53475241u /* "ARGS" */
#if defined(__x86_64__)
#define UNAOS_ARGS_PAGE 0x100001ff000ull
#elif defined(__aarch64__)
#define UNAOS_ARGS_PAGE 0x78401ff000ull
#endif

#endif /* _UNAOS_SYSCALL_H */
