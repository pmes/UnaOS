/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* Print what unaos/syscall.h says, so that a script can compare it with what
 * the kernel says. Build it for the machine at hand and run it there:
 *
 *   clang -std=c11 -Wall -I kernel-headers abi-facts.c -o abi-facts
 *   ./abi-facts | LC_ALL=C sort
 *
 * One line for each fact, in any order. Names are the kernel's (una-abi), also
 * where C has another one. Numbers are decimal and unsigned, 64 bits wide.
 *
 *   call <number> <name> args <n> <name1>,<name2>,...
 *   struct <name> size <n>
 *   field <struct>.<field> offset <n> size <n>
 *   const <NAME> <value>
 *
 * The header cannot express how many arguments a call has except in words.
 * Those numbers are written here, as llvm-libc makes the calls.
 */
#include <stddef.h>
#include <stdio.h>
#include <unaos/param.h>
#include <unaos/syscall.h>

#define CALL(number, name, args, names)                                        \
  printf("call %d " name " args %d%s\n", number, args,                         \
         sizeof(names) > 1 ? " " names : "")
#define STRUCT(type, name)                                                     \
  printf("struct " name " size %zu\n", sizeof(struct type))
#define FIELD(type, field, name)                                               \
  printf("field " name " offset %zu size %zu\n", offsetof(struct type, field), \
         sizeof(((struct type *)0)->field))
#define CONST(value, name)                                                     \
  printf("const " name " %llu\n", (unsigned long long)(value))

int main(void) {
  CALL(SYS_WRITE, "SYS_WRITE", 3, "fd,buf,len");
  CALL(SYS_EXIT, "SYS_EXIT", 1, "status");
  CALL(SYS_YIELD, "SYS_YIELD", 0, "");
  CALL(SYS_SLEEP_MS, "SYS_SLEEP_MS", 1, "ms");
  CALL(SYS_GETRANDOM, "SYS_GETRANDOM", 2, "buf,len");
  CALL(SYS_WHOAMI, "SYS_WHOAMI", 2, "buf,len");
  CALL(SYS_TIME, "SYS_TIME", 0, "");
  CALL(SYS_KILL, "SYS_KILL", 1, "pid");
  CALL(SYS_WAIT_PID, "SYS_WAIT_PID", 3, "pid,out_ptr,flags");
  CALL(SYS_SPAWN_REQ, "SYS_SPAWN_REQ", 2, "req,len");
  CALL(SYS_PIPE, "SYS_PIPE", 1, "out");
  CALL(SYS_POLL, "SYS_POLL", 3, "items,count,ns");
  CALL(SYS_THREAD_EXIT, "SYS_THREAD_EXIT", 0, "");
  CALL(SYS_THREAD_JOIN, "SYS_THREAD_JOIN", 1, "handle");
  CALL(SYS_FUTEX, "SYS_FUTEX", 3, "uaddr,op,val");
  CALL(SYS_THREAD_PTR, "SYS_THREAD_PTR", 2, "op,value");
  CALL(SYS_THREAD_START, "SYS_THREAD_START", 2, "desc,len");
  CALL(SYS_FUTEX_WAIT_FOR, "SYS_FUTEX_WAIT_FOR", 3, "addr,expected,ns");
  CALL(SYS_THREAD_DETACH, "SYS_THREAD_DETACH", 1, "handle");
  CALL(SYS_QUERY_NUM, "SYS_QUERY_NUM", 1, "what");
  CALL(SYS_MAP, "SYS_MAP", 3, "addr,len,prot");
  CALL(SYS_UNMAP, "SYS_UNMAP", 2, "addr,len");
  CALL(SYS_PROTECT, "SYS_PROTECT", 3, "addr,len,prot");
  CALL(SYS_MAP_FILE, "SYS_MAP_FILE", 4, "handle,offset,len,prot");
  CALL(SYS_FILE_OPEN, "SYS_FILE_OPEN", 3, "path,path_len,flags");
  CALL(SYS_FILE_READ, "SYS_FILE_READ", 4, "handle,buf,len,offset");
  CALL(SYS_FILE_WRITE, "SYS_FILE_WRITE", 4, "handle,buf,len,offset");
  CALL(SYS_FILE_SEEK, "SYS_FILE_SEEK", 3, "handle,offset,whence");
  CALL(SYS_FILE_STAT, "SYS_FILE_STAT", 3, "handle,out,len");
  CALL(SYS_PATH_STAT, "SYS_PATH_STAT", 4, "path,path_len,out,len");
  CALL(SYS_FILE_SET_LEN, "SYS_FILE_SET_LEN", 2, "handle,len");
  CALL(SYS_FILE_SYNC, "SYS_FILE_SYNC", 1, "handle");
  CALL(SYS_FILE_CLOSE, "SYS_FILE_CLOSE", 1, "handle");
  CALL(SYS_FILE_DUP, "SYS_FILE_DUP", 2, "handle,onto");
  CALL(SYS_FOLDER_LIST, "SYS_FILE_LIST", 3, "handle,buf,len");
  CALL(SYS_FOLDER_MAKE, "SYS_FOLDER_MAKE", 2, "path,path_len");
  CALL(SYS_FOLDER_REMOVE, "SYS_FOLDER_REMOVE", 2, "path,path_len");
  CALL(SYS_PATH_RENAME, "SYS_PATH_RENAME", 4, "from,from_len,to,to_len");
  CALL(SYS_PATH_REMOVE, "SYS_PATH_REMOVE", 2, "path,path_len");
  CALL(SYS_CWD_GET, "SYS_FOLDER_GET", 2, "buf,len");
  CALL(SYS_CWD_SET, "SYS_FOLDER_SET", 2, "path,path_len");
  CALL(SYS_FILE_SET_TIMES, "SYS_FILE_SET_TIMES", 3, "handle,times,len");
  CALL(SYS_START_INFO, "SYS_START_INFO", 3, "which,buf,len");

  STRUCT(unaos_wait_status, "WaitStatus");
  FIELD(unaos_wait_status, kind, "WaitStatus.kind");
  FIELD(unaos_wait_status, rsv, "WaitStatus.rsv");
  FIELD(unaos_wait_status, code, "WaitStatus.code");

  STRUCT(unaos_spawn_arg, "SpawnArg");
  FIELD(unaos_spawn_arg, ptr, "SpawnArg.ptr");
  FIELD(unaos_spawn_arg, len, "SpawnArg.len");

  STRUCT(unaos_spawn_req, "SpawnReq");
  FIELD(unaos_spawn_req, path, "SpawnReq.path");
  FIELD(unaos_spawn_req, args, "SpawnReq.args");
  FIELD(unaos_spawn_req, args_len, "SpawnReq.args_len");
  FIELD(unaos_spawn_req, env, "SpawnReq.env");
  FIELD(unaos_spawn_req, env_len, "SpawnReq.env_len");
  FIELD(unaos_spawn_req, cwd, "SpawnReq.cwd");
  FIELD(unaos_spawn_req, stdio, "SpawnReq.stdio");

  STRUCT(unaos_poll_item, "PollItem");
  FIELD(unaos_poll_item, handle, "PollItem.handle");
  FIELD(unaos_poll_item, want, "PollItem.want");
  FIELD(unaos_poll_item, ready, "PollItem.ready");

  STRUCT(unaos_thread_start, "ThreadStart");
  FIELD(unaos_thread_start, entry, "ThreadStart.entry");
  FIELD(unaos_thread_start, stack, "ThreadStart.sp");
  FIELD(unaos_thread_start, arg, "ThreadStart.arg");
  FIELD(unaos_thread_start, thread_pointer, "ThreadStart.tp");
  FIELD(unaos_thread_start, map, "ThreadStart.map_addr");
  FIELD(unaos_thread_start, map_len, "ThreadStart.map_len");
  FIELD(unaos_thread_start, flags, "ThreadStart.flags");

  STRUCT(unaos_times, "FileTimes");
  FIELD(unaos_times, flags, "FileTimes.flags");
  FIELD(unaos_times, reserved, "FileTimes.reserved");
  FIELD(unaos_times, modified, "FileTimes.modified");
  FIELD(unaos_times, accessed, "FileTimes.accessed");
  FIELD(unaos_times, modified_ns, "FileTimes.modified_ns");
  FIELD(unaos_times, accessed_ns, "FileTimes.accessed_ns");

  STRUCT(unaos_stat, "FileStat");
  FIELD(unaos_stat, kind, "FileStat.kind");
  FIELD(unaos_stat, flags, "FileStat.flags");
  FIELD(unaos_stat, size, "FileStat.size");
  FIELD(unaos_stat, id, "FileStat.id");
  FIELD(unaos_stat, modified, "FileStat.modified");
  FIELD(unaos_stat, volume, "FileStat.volume");
  FIELD(unaos_stat, created, "FileStat.created");
  FIELD(unaos_stat, accessed, "FileStat.accessed");
  FIELD(unaos_stat, modified_ns, "FileStat.modified_ns");
  FIELD(unaos_stat, created_ns, "FileStat.created_ns");
  FIELD(unaos_stat, accessed_ns, "FileStat.accessed_ns");
  FIELD(unaos_stat, reserved, "FileStat.reserved");

  STRUCT(unaos_list_entry, "ListEntry");
  FIELD(unaos_list_entry, id, "ListEntry.id");
  FIELD(unaos_list_entry, size, "ListEntry.size");
  FIELD(unaos_list_entry, name_len, "ListEntry.name_len");
  FIELD(unaos_list_entry, kind, "ListEntry.kind");

  CONST(EXEC_PAGESIZE, "PAGE");
  CONST(offsetof(struct unaos_args_page, argv), "ARGS_HDR_LEN");
  CONST(UNAOS_GETRANDOM_MAX, "GETRANDOM_MAX");
  CONST(UNAOS_WAIT_NOHANG, "WAIT_NOHANG");
  CONST(UNAOS_WAIT_EXITED, "WAIT_EXITED");
  CONST(UNAOS_WAIT_KILLED, "WAIT_KILLED");
  CONST(UNAOS_WAIT_FAULTED, "WAIT_FAULTED");
  CONST(UNAOS_HANDLE_NULL, "HANDLE_NULL");
  CONST(UNAOS_POLL_READ, "POLL_READ");
  CONST(UNAOS_POLL_WRITE, "POLL_WRITE");
  CONST(UNAOS_POLL_END, "POLL_END");
  CONST(UNAOS_FUTEX_WAKE, "FUTEX_WAKE");
  CONST(UNAOS_THREAD_PTR_GET, "THREAD_PTR_GET");
  CONST(UNAOS_THREAD_PTR_SET, "THREAD_PTR_SET");
  CONST(UNAOS_NO_TIMEOUT, "FUTEX_FOREVER");
  CONST(UNAOS_NUM_CPUS, "QUERY_CPUS");
  CONST(UNAOS_NUM_CLOCK, "QUERY_BOOT_NS");
  CONST(UNAOS_NUM_PID, "QUERY_PID");
  CONST(UNAOS_NUM_THREAD, "QUERY_TID");
  CONST(UNAOS_PROT_NONE, "PROT_NONE");
  CONST(UNAOS_PROT_READ, "PROT_READ");
  CONST(UNAOS_PROT_WRITE, "PROT_WRITE");
  CONST(UNAOS_PATH_MAX, "FILE_PATH_MAX");
  CONST(UNAOS_OPEN_READ, "FILE_O_READ");
  CONST(UNAOS_OPEN_WRITE, "FILE_O_WRITE");
  CONST(UNAOS_OPEN_APPEND, "FILE_O_APPEND");
  CONST(UNAOS_OPEN_CREATE, "FILE_O_CREATE");
  CONST(UNAOS_OPEN_CREATE_NEW, "FILE_O_CREATE_NEW");
  CONST(UNAOS_OPEN_TRUNCATE, "FILE_O_TRUNCATE");
  CONST(UNAOS_AT_POSITION, "FILE_AT_POS");
  CONST(UNAOS_IO_MAX, "FILE_IO_MAX");
  CONST(UNAOS_SEEK_START, "FILE_SEEK_START");
  CONST(UNAOS_SEEK_CURRENT, "FILE_SEEK_CURRENT");
  CONST(UNAOS_SEEK_END, "FILE_SEEK_END");
  CONST(UNAOS_KIND_FILE, "FILE_KIND_FILE");
  CONST(UNAOS_KIND_FOLDER, "FILE_KIND_FOLDER");
  CONST(UNAOS_KIND_PIPE, "FILE_KIND_PIPE");
  CONST(UNAOS_KIND_CONSOLE, "FILE_KIND_CONSOLE");
  CONST(UNAOS_KIND_NULL, "FILE_KIND_NULL");
  CONST(UNAOS_STAT_HAS_ID, "STAT_HAS_ID");
  CONST(UNAOS_STAT_HAS_MODIFIED, "STAT_HAS_MTIME");
  CONST(UNAOS_STAT_HAS_CREATED, "STAT_HAS_CREATED");
  CONST(UNAOS_STAT_HAS_ACCESSED, "STAT_HAS_ACCESSED");
  CONST(UNAOS_ANY_HANDLE, "FILE_DUP_ANY");
  CONST(UNAOS_LIST_MIN, "LIST_MIN");
  CONST(UNAOS_START_ENV, "START_ENV");
  CONST(UNAOS_START_FOLDER, "START_FOLDER");
  CONST(UNAOS_START_EXE, "START_PROGRAM");
  CONST(UNAOS_START_ARGS, "START_ARGS");
  CONST(UNAOS_ARGS_MAX, "ARGS_MAX");
  CONST(UNAOS_ARGS_MAGIC, "ARGS_MAGIC");
  CONST(UNAOS_ARGS_PAGE, "USER_ARGS_VA");
  return 0;
}
