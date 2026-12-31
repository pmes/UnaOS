/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* Sockets, select, names and addresses, on LLVM's C library. All of it stays in
 * this machine, on 127.0.0.1 and ::1. As hello.c: PASS or FAIL, and the number
 * of FAIL lines is the exit code. A kernel without sockets: NOT RUN.
 *
 *   net.ELF [a name to look up on the network]
 */
/* For the strerror_r of GNU. The other one is in system.c. */
#define _GNU_SOURCE

#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/select.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <sys/uio.h>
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

static int fails(long result, int error) {
  return result == -1 && errno == error;
}

static long milliseconds(void) {
  struct timespec now;
  clock_gettime(CLOCK_MONOTONIC, &now);
  return now.tv_sec * 1000 + now.tv_nsec / 1000000;
}

static int option(int fd, int level, int name) {
  int value = -1;
  socklen_t size = sizeof(value);
  return getsockopt(fd, level, name, &value, &size) == 0 &&
                 size == sizeof(value)
             ? value
             : -1;
}

static int set(int fd, int level, int name, int value) {
  return setsockopt(fd, level, name, &value, sizeof(value));
}

/* A socket on a free port of 127.0.0.1, and its address. */
static int bound(int type, struct sockaddr_in *address) {
  socklen_t size = sizeof(*address);
  const int fd = socket(AF_INET, type, 0);
  *address = (struct sockaddr_in){.sin_family = AF_INET};
  address->sin_addr.s_addr = htonl(INADDR_LOOPBACK);
  if (fd < 0 || bind(fd, (struct sockaddr *)address, size) != 0 ||
      getsockname(fd, (struct sockaddr *)address, &size) != 0 ||
      size != sizeof(*address) || address->sin_port == 0)
    return -1;
  return fd;
}

static void addresses(void) {
  unsigned char bytes[16];
  char text[INET6_ADDRSTRLEN];
  check("inet_pton and inet_ntop, IPv4",
        inet_pton(AF_INET, "10.0.200.1", bytes) == 1 &&
            memcmp(bytes, "\12\0\310\1", 4) == 0 &&
            inet_ntop(AF_INET, bytes, text, sizeof(text)) != NULL &&
            strcmp(text, "10.0.200.1") == 0);
  check("inet_pton and inet_ntop, IPv6",
        inet_pton(AF_INET6, "2001:DB8::a:0:1", bytes) == 1 &&
            inet_ntop(AF_INET6, bytes, text, sizeof(text)) != NULL &&
            strcmp(text, "2001:db8::a:0:1") == 0);
  check("inet_pton, no addresses",
        inet_pton(AF_INET, "10.0.0.256", bytes) == 0 &&
            inet_pton(AF_INET, "10.0.0.01", bytes) == 0 &&
            inet_pton(AF_INET6, "1::2::3", bytes) == 0 &&
            inet_pton(AF_INET6, "1:2:3:4:5:6:7", bytes) == 0);
  fd_set set;
  FD_ZERO(&set);
  FD_SET(0, &set);
  FD_SET(1, &set);
  FD_SET(2, &set);
  FD_CLR(1, &set);
  check("FD_CLR clears one",
        FD_ISSET(0, &set) && !FD_ISSET(1, &set) && FD_ISSET(2, &set));
  check("in6addr_loopback",
        inet_ntop(AF_INET6, &in6addr_loopback, text, sizeof(text)) != NULL &&
            strcmp(text, "::1") == 0);
}

static int count(const struct addrinfo *list, int family, int type) {
  int number = 0;
  for (; list != NULL; list = list->ai_next)
    number += list->ai_family == family && list->ai_socktype == type &&
              list->ai_addr->sa_family == family;
  return number;
}

static void names(void) {
  struct addrinfo *list = NULL, hints = {.ai_flags = AI_NUMERICHOST};
  check("getaddrinfo, a number and a service",
        getaddrinfo("127.0.0.1", "https", &hints, &list) == 0 &&
            count(list, AF_INET, SOCK_STREAM) == 1 &&
            count(list, AF_INET, SOCK_DGRAM) == 1 &&
            ((struct sockaddr_in *)list->ai_addr)->sin_port == htons(443));
  freeaddrinfo(list);
  check("getaddrinfo, an IPv6 number with its interface",
        getaddrinfo("fe80::1%3", "80", &hints, &list) == 0 &&
            ((struct sockaddr_in6 *)list->ai_addr)->sin6_scope_id == 3);
  freeaddrinfo(list);
  check("getaddrinfo, a name where a number must be: EAI_NONAME",
        getaddrinfo("localhost", NULL, &hints, &list) == EAI_NONAME);
  hints = (struct addrinfo){.ai_flags = AI_PASSIVE, .ai_socktype = SOCK_STREAM};
  check("getaddrinfo, where to listen",
        getaddrinfo(NULL, "0", &hints, &list) == 0 &&
            count(list, AF_INET, SOCK_STREAM) == 1 &&
            ((struct sockaddr_in *)list->ai_addr)->sin_addr.s_addr ==
                INADDR_ANY);
  freeaddrinfo(list);
  hints = (struct addrinfo){.ai_socktype = SOCK_STREAM};
  check("getaddrinfo, localhost",
        getaddrinfo("localhost", "80", &hints, &list) == 0 &&
            count(list, AF_INET, SOCK_STREAM) == 1);
  freeaddrinfo(list);
  hints.ai_family = AF_INET6;
  hints.ai_flags = AI_V4MAPPED | AI_ALL;
  char text[NI_MAXHOST], port[NI_MAXSERV];
  int mapped = 0;
  check("getaddrinfo, IPv4 as IPv6",
        getaddrinfo("127.0.0.1", "80", &hints, &list) == 0 &&
            getnameinfo(list->ai_addr, list->ai_addrlen, text, sizeof(text),
                        port, sizeof(port), NI_NUMERICHOST) == 0 &&
            (mapped = strcmp(text, "::ffff:127.0.0.1") == 0) &&
            strcmp(port, "http") == 0);
  if (mapped)
    freeaddrinfo(list);
  check("getaddrinfo, errors",
        getaddrinfo("1.2.3.4", "no-service", NULL, &list) == EAI_SERVICE &&
            getaddrinfo(NULL, NULL, NULL, &list) == EAI_NONAME &&
            strlen(gai_strerror(EAI_SERVICE)) > 0);
}

/* What a client does, in a thread of its own. */
static void *client(void *arg) {
  const struct sockaddr_in *server = arg;
  char answer[8] = "";
  struct iovec parts[3] = {{"one ", 4}, {"", 0}, {"two", 3}};
  struct msghdr message = {.msg_iov = parts, .msg_iovlen = 3};
  const int fd = socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, IPPROTO_TCP);
  const int right =
      fd >= 0 &&
      connect(fd, (const struct sockaddr *)server, sizeof(*server)) == 0 &&
      sendmsg(fd, &message, MSG_NOSIGNAL) == 7 &&
      recv(fd, answer, 6, MSG_WAITALL) == 6 && strcmp(answer, "answer") == 0 &&
      shutdown(fd, SHUT_WR) == 0 && recv(fd, answer, 1, 0) == 0;
  if (!right)
    printf("      the client: errno %d: %s\n", errno, strerror(errno));
  close(fd);
  return (void *)(size_t)right;
}

static void stream(void) {
  struct sockaddr_in server, peer = {0};
  socklen_t size = sizeof(peer);
  const int listener = bound(SOCK_STREAM, &server);
  check("bind and getsockname: a free port", listener >= 0);
  check("listen", listen(listener, 8) == 0 &&
                      option(listener, SOL_SOCKET, SO_ACCEPTCONN) == 1);
  struct pollfd item = {listener, POLLIN, 0};
  check("poll: nobody has called", poll(&item, 1, 0) == 0);
  check("O_NONBLOCK on it, accept: EAGAIN",
        fcntl(listener, F_SETFL, O_NONBLOCK) == 0 &&
            fails(accept(listener, NULL, NULL), EAGAIN) &&
            fcntl(listener, F_SETFL, 0) == 0);

  pthread_t thread;
  pthread_create(&thread, NULL, client, &server);
  fd_set readable;
  FD_ZERO(&readable);
  FD_SET(listener, &readable);
  struct timeval limit = {10, 0};
  check("select: a client calls",
        select(listener + 1, &readable, NULL, NULL, &limit) == 1 &&
            FD_ISSET(listener, &readable));
  const int fd =
      accept4(listener, (struct sockaddr *)&peer, &size, SOCK_NONBLOCK);
  check("accept4, and who it is",
        fd >= 0 && size == sizeof(peer) && peer.sin_family == AF_INET &&
            peer.sin_addr.s_addr == htonl(INADDR_LOOPBACK) &&
            peer.sin_port != 0 && fcntl(fd, F_GETFL) == O_NONBLOCK);
  int no = 0, waiting = 0;
  check("ioctl(FIONBIO)",
        ioctl(fd, FIONBIO, &no) == 0 && fcntl(fd, F_GETFL) == 0);
  char text[16] = "", first[5] = "", second[8] = "";
  check("recv with MSG_WAITALL and MSG_PEEK",
        recv(fd, first, 1, MSG_WAITALL) == 1 && first[0] == 'o' &&
            recv(fd, text, 1, MSG_PEEK) == 1 && text[0] == 'n');
  while (ioctl(fd, FIONREAD, &waiting) == 0 && waiting < 6)
    usleep(1000);
  check("ioctl(FIONREAD)", waiting == 6);
  struct iovec parts[2] = {{first, 3}, {second, sizeof(second)}};
  check("readv", readv(fd, parts, 2) == 6 && memcmp(first, "ne ", 3) == 0 &&
                     strcmp(second, "two") == 0);
  check("recv with MSG_DONTWAIT: EAGAIN",
        fails(recv(fd, text, 1, MSG_DONTWAIT), EAGAIN));
  limit = (struct timeval){0, 30000};
  long start = milliseconds();
  check("SO_RCVTIMEO: EAGAIN after 30 ms",
        setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &limit, sizeof(limit)) == 0 &&
            fails(recv(fd, text, 1, 0), EAGAIN) &&
            milliseconds() - start >= 29);
  FD_ZERO(&readable);
  FD_SET(fd, &readable);
  limit.tv_usec = 20000;
  start = milliseconds();
  check("select, 20 ms: nothing",
        select(fd + 1, &readable, NULL, NULL, &limit) == 0 &&
            !FD_ISSET(fd, &readable) && milliseconds() - start >= 19);
  limit = (struct timeval){0, 0};
  setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &limit, sizeof(limit));
  struct iovec answer[2] = {{"ans", 3}, {"wer", 3}};
  check("writev", writev(fd, answer, 2) == 6);
  check("the client shut down: read gives 0", read(fd, text, 1) == 0);
  void *right = NULL;
  close(fd);
  pthread_join(thread, &right);
  check("the client's side", right != NULL);
  close(listener);

  const int late = socket(AF_INET, SOCK_STREAM, 0);
  check("connect, nobody listens: ECONNREFUSED",
        fails(connect(late, (struct sockaddr *)&server, sizeof(server)),
              ECONNREFUSED));
  close(late);
}

static void without_waiting(void) {
  struct sockaddr_in server;
  const int listener = bound(SOCK_STREAM, &server);
  listen(listener, 8);
  const int fd = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK, 0);
  const int result = connect(fd, (struct sockaddr *)&server, sizeof(server));
  struct pollfd item = {fd, POLLOUT, 0};
  check("connect without waiting, poll and SO_ERROR",
        (result == 0 || errno == EINPROGRESS) && poll(&item, 1, 10000) == 1 &&
            (item.revents & POLLOUT) && option(fd, SOL_SOCKET, SO_ERROR) == 0);
  socklen_t size = sizeof(server);
  struct sockaddr_in peer;
  check("getpeername", getpeername(fd, (struct sockaddr *)&peer, &size) == 0 &&
                           peer.sin_port == server.sin_port);
  close(fd);
  close(listener);
}

static void datagrams(void) {
  struct sockaddr_in one, two, from = {0};
  const int a = bound(SOCK_DGRAM, &one), b = bound(SOCK_DGRAM, &two);
  char text[4] = "", rest[2] = "";
  struct iovec parts[2] = {{text, 3}, {rest, 1}};
  struct msghdr message = {.msg_name = &from,
                           .msg_namelen = sizeof(from),
                           .msg_iov = parts,
                           .msg_iovlen = 2};
  check("sendto and recvfrom",
        sendto(a, "abc", 3, 0, (struct sockaddr *)&two, sizeof(two)) == 3 &&
            recvfrom(b, text, sizeof(text), 0, NULL, NULL) == 3 &&
            memcmp(text, "abc", 3) == 0);
  check("recvmsg: two buffers, the sender, and MSG_TRUNC",
        sendto(a, "defghi", 6, 0, (struct sockaddr *)&two, sizeof(two)) == 6 &&
            recvmsg(b, &message, 0) == 4 && memcmp(text, "def", 3) == 0 &&
            rest[0] == 'g' && (message.msg_flags & MSG_TRUNC) &&
            message.msg_namelen == sizeof(from) &&
            from.sin_port == one.sin_port);
  check("connect, send, and connect to nobody again",
        connect(a, (struct sockaddr *)&two, sizeof(two)) == 0 &&
            send(a, "x", 1, 0) == 1 && recv(b, text, 4, 0) == 1 &&
            connect(a, &(struct sockaddr){.sa_family = AF_UNSPEC},
                    sizeof(struct sockaddr_in)) == 0 &&
            fails(send(a, "x", 1, 0), EDESTADDRREQ));
  close(a);
  close(b);
}

static void ipv6(void) {
  const int a = socket(AF_INET6, SOCK_STREAM, 0),
            b = socket(AF_INET6, SOCK_STREAM, 0);
  struct sockaddr_in6 address = {.sin6_family = AF_INET6,
                                 .sin6_addr = in6addr_loopback};
  struct sockaddr_storage peer;
  socklen_t size = sizeof(address);
  int c = -1;
  check("IPv6: bind, listen, connect, accept",
        bind(a, (struct sockaddr *)&address, size) == 0 && listen(a, 1) == 0 &&
            getsockname(a, (struct sockaddr *)&address, &size) == 0 &&
            connect(b, (struct sockaddr *)&address, size) == 0 &&
            (size = sizeof(peer),
             c = accept(a, (struct sockaddr *)&peer, &size)) >= 0 &&
            size == sizeof(address) && peer.ss_family == AF_INET6);
  close(a);
  close(b);
  close(c);
}

static void options(void) {
  const int fd = socket(AF_INET, SOCK_STREAM, 0);
  check("SO_TYPE, SO_DOMAIN, SO_PROTOCOL",
        option(fd, SOL_SOCKET, SO_TYPE) == SOCK_STREAM &&
            option(fd, SOL_SOCKET, SO_DOMAIN) == AF_INET &&
            option(fd, SOL_SOCKET, SO_PROTOCOL) == IPPROTO_TCP);
  check("TCP_NODELAY and SO_KEEPALIVE",
        set(fd, IPPROTO_TCP, TCP_NODELAY, 1) == 0 &&
            option(fd, IPPROTO_TCP, TCP_NODELAY) == 1 &&
            set(fd, SOL_SOCKET, SO_KEEPALIVE, 1) == 0 &&
            option(fd, SOL_SOCKET, SO_KEEPALIVE) == 1);
  check("TCP_KEEPIDLE", set(fd, IPPROTO_TCP, TCP_KEEPIDLE, 60) == 0 &&
                            option(fd, IPPROTO_TCP, TCP_KEEPIDLE) == 60);
  check("TCP_KEEPINTVL, or EOPNOTSUPP from a kernel that has it not yet",
        set(fd, IPPROTO_TCP, TCP_KEEPINTVL, 10) == 0
            ? option(fd, IPPROTO_TCP, TCP_KEEPINTVL) == 10
            : errno == EOPNOTSUPP);
  struct linger linger = {1, 5};
  socklen_t size = sizeof(linger);
  check("SO_LINGER",
        setsockopt(fd, SOL_SOCKET, SO_LINGER, &linger, size) == 0 &&
            (linger = (struct linger){0, 0},
             getsockopt(fd, SOL_SOCKET, SO_LINGER, &linger, &size)) == 0 &&
            linger.l_onoff == 1 && linger.l_linger == 5);
  struct timeval time = {1, 500000};
  size = sizeof(time);
  check("SO_SNDTIMEO",
        setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &time, size) == 0 &&
            (time.tv_sec = 0,
             getsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &time, &size)) == 0 &&
            time.tv_sec == 1 && time.tv_usec == 500000);
  /* The kernel chooses the size, and says which. */
  check("SO_RCVBUF and SO_SNDBUF",
        set(fd, SOL_SOCKET, SO_RCVBUF, 4096) == 0 &&
            set(fd, SOL_SOCKET, SO_SNDBUF, 4096) == 0 &&
            option(fd, SOL_SOCKET, SO_RCVBUF) >= 4096 &&
            option(fd, SOL_SOCKET, SO_SNDBUF) >= 4096);
  check("SO_REUSEADDR", set(fd, SOL_SOCKET, SO_REUSEADDR, 1) == 0);
  check("an option that nobody knows: ENOPROTOOPT",
        fails(set(fd, SOL_SOCKET, 9999, 1), ENOPROTOOPT));
  check("an option of a file: ENOTSOCK",
        fails(set(STDOUT_FILENO, SOL_SOCKET, SO_KEEPALIVE, 1), ENOTSOCK));
  check("other families and kinds are refused",
        fails(socket(1, SOCK_STREAM, 0), EAFNOSUPPORT) &&
            fails(socket(AF_INET, 3, 0), EPROTOTYPE) &&
            fails(socket(AF_INET, SOCK_STREAM, IPPROTO_UDP), EPROTONOSUPPORT));
  close(fd);
  struct pollfd items[2] = {{fd, POLLIN, 0}, {-1, POLLIN, 0}};
  check("poll of a closed one: POLLNVAL",
        poll(items, 2, 0) == 1 && items[0].revents == POLLNVAL);
}

int main(int argc, char **argv) {
  char text[64] = "";
  char *(*const gnu)(int, char *, size_t) = strerror_r;
  check("strerror_r with _GNU_SOURCE, and it writes the buffer",
        strcmp(gnu(ENOENT, text, sizeof(text)), "No such file or directory") ==
                0 &&
            strcmp(text, "No such file or directory") == 0 &&
            strcmp(gnu(ENOENT, text, 4), "No ") == 0 &&
            strcmp(gnu(9999, text, sizeof(text)), "Unknown error 9999") == 0);
  addresses();
  names();
  const int fd = socket(AF_INET, SOCK_STREAM, 0);
  if (fd < 0 && errno == ENOSYS) {
    printf("NOT RUN  sockets: this kernel has none\n");
    printf("net: %d FAIL\n", failed);
    return failed;
  }
  check("socket", fd >= 0 && close(fd) == 0);
  stream();
  without_waiting();
  datagrams();
  ipv6();
  options();
  if (argc > 1) {
    struct addrinfo *list = NULL, hints = {.ai_socktype = SOCK_STREAM};
    const int error = getaddrinfo(argv[1], NULL, &hints, &list);
    check("getaddrinfo, a name on the network", error == 0);
    if (error != 0)
      printf("      %s: %s\n", argv[1], gai_strerror(error));
    for (struct addrinfo *item = list; item != NULL; item = item->ai_next) {
      char text[NI_MAXHOST];
      getnameinfo(item->ai_addr, item->ai_addrlen, text, sizeof(text), NULL, 0,
                  NI_NUMERICHOST);
      printf("      %s\n", text);
    }
    freeaddrinfo(list);
  }
  printf("net: %d FAIL\n", failed);
  return failed;
}
