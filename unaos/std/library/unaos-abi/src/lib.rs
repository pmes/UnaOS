//! The part of the UnaOS system call interface that `std` uses: numbers, flags and memory layouts.
//!
//! How a call is made is the processor's part, in `arch`:
//!
//! | | instruction | number | arguments | answer |
//! | --- | --- | --- | --- | --- |
//! | x86_64 | `syscall` | rax | rdi, rsi, rdx, r10 | rax |
//! | aarch64 | `svc #0` | x8 | x0 to x5 | x0 |
//!
//! No call has more than four arguments yet.
//! An answer is zero or more for success, one of the errors below for failure.

#![no_std]

#[cfg_attr(target_arch = "x86_64", path = "arch/x86_64.rs")]
#[cfg_attr(target_arch = "aarch64", path = "arch/aarch64.rs")]
mod arch;
mod calls;

pub use calls::*;

// System call numbers.
pub const SYS_WRITE: u64 = 1;
pub const SYS_EXIT: u64 = 2;
pub const SYS_YIELD: u64 = 4;
pub const SYS_SLEEP_MS: u64 = 5;
pub const SYS_GETINFO: u64 = 7;
pub const SYS_GETRANDOM: u64 = 56;
pub const SYS_SBRK: u64 = 58;
pub const SYS_WHOAMI: u64 = 61;
pub const SYS_TIME: u64 = 63;
pub const SYS_KILL: u64 = 72;

/// `(pid, *mut WaitStatus, flags)`: how a child of the caller ended. `ECHILD` if it is not a child
/// or was already collected.
pub const SYS_WAIT_PID: u64 = 82;
/// Answer `EAGAIN` instead of waiting while the child runs.
pub const WAIT_NOHANG: u64 = 1;
// `WaitStatus::kind`.
pub const WAIT_EXITED: u32 = 0;
pub const WAIT_KILLED: u32 = 1;
pub const WAIT_FAULTED: u32 = 2;

/// What `SYS_WAIT_PID` writes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct WaitStatus {
    pub kind: u32,
    pub rsv: u32,
    /// The exit code, if `kind` is `WAIT_EXITED`.
    pub code: u64,
}

// Threads and memory.
pub const SYS_THREAD_EXIT: u64 = 22;
pub const SYS_THREAD_JOIN: u64 = 23;
/// Waking only; `SYS_FUTEX_WAIT_FOR` waits.
pub const SYS_FUTEX: u64 = 26;
pub const FUTEX_WAKE: u64 = 1;
pub const SYS_THREAD_PTR: u64 = 90;
pub const THREAD_PTR_SET: u64 = 1;
pub const SYS_THREAD_START: u64 = 91;
pub const SYS_FUTEX_WAIT_FOR: u64 = 92;
pub const SYS_THREAD_DETACH: u64 = 93;
pub const SYS_QUERY_NUM: u64 = 94;
pub const SYS_MAP: u64 = 95;
pub const SYS_UNMAP: u64 = 96;
pub const SYS_PROTECT: u64 = 97;
pub const SYS_MAP_FILE: u64 = 98;
pub const SYS_HOST_NAME: u64 = 99;

/// What `SYS_THREAD_START` reads.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ThreadStart {
    /// Entered with `sp` as its stack pointer and `arg` as a function's first argument.
    pub entry: u64,
    /// The stack's upper end, a multiple of 16.
    pub sp: u64,
    pub arg: u64,
    pub tp: u64,
    /// Pages the kernel unmaps when the thread is off its stack, before a join comes back.
    pub map_addr: u64,
    pub map_len: u64,
    /// 0.
    pub flags: u64,
}
pub const PAGE: usize = 4096;
pub const PROT_NONE: u64 = 0;
pub const PROT_READ: u64 = 1;
pub const PROT_WRITE: u64 = 2;
pub const PROT_EXEC: u64 = 4;
pub const FUTEX_FOREVER: u64 = u64::MAX;
/// How many threads of this program can run at one time.
pub const QUERY_CPUS: u64 = 0;
/// Nanoseconds since boot. Never less than any thread was told before.
pub const QUERY_BOOT_NS: u64 = 1;
/// The program's pid, the same in each of its threads.
pub const QUERY_PID: u64 = 2;
/// The calling thread, a number of its own in the whole system.
pub const QUERY_TID: u64 = 3;
/// aarch64: what the processor can do, in the bits of Linux's `AT_HWCAP`, and only what programs
/// may use. `EINVAL` elsewhere.
pub const QUERY_HWCAP: u64 = 4;
/// The same of `AT_HWCAP2`.
pub const QUERY_HWCAP2: u64 = 5;

// Children and pipes.
pub const SYS_SPAWN_REQ: u64 = 83;
pub const SYS_PIPE: u64 = 84;
pub const SYS_STOP_HANDLE: u64 = 85;
pub const SYS_STOP: u64 = 86;
pub const SYS_CONSOLE_SIZE: u64 = 88;
pub const SYS_CONSOLE_SET_SIZE: u64 = 146;
pub const SYS_WALL_TIME: u64 = 147;
pub const SYS_POLL: u64 = 89;
pub const SYS_START_INFO: u64 = 117;

/// One piece of memory that a `SpawnReq` names.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SpawnArg {
    pub ptr: u64,
    pub len: u64,
}
/// What `SYS_SPAWN_REQ` reads.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SpawnReq {
    pub path: SpawnArg,
    /// `args_len` `SpawnArg`s, the program's name first.
    pub args: u64,
    pub args_len: u64,
    /// `env_len` `SpawnArg`s, each `NAME=value`: all the child gets.
    pub env: u64,
    pub env_len: u64,
    /// The child's working folder. Empty for the user's home, if there is one.
    pub cwd: SpawnArg,
    /// The caller's handles, or `HANDLE_NULL`.
    pub stdio: [u64; 3],
    /// `extra_len` `SpawnHandle`s, no `child` twice.
    pub extra: u64,
    pub extra_len: u64,
}
/// The length of a `SpawnReq` without its last two fields. A kernel that does not know them answers
/// `EINVAL` for the whole.
pub const SPAWN_REQ_LEN_1: usize = 88;
/// One more handle for a child: a duplicate of the caller's `handle`, as the child's number `child`
/// (3 or more, below 1024).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SpawnHandle {
    pub child: u64,
    pub handle: u64,
}
/// The most that a child's words and variables may be together, each with a zero byte at its end.
pub const SPAWN_WORDS_MAX: usize = 2 * 1024 * 1024;
/// Reads end at once; writes are taken and thrown away.
pub const HANDLE_NULL: u64 = u64::MAX;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct PollItem {
    pub handle: u64,
    pub want: u32,
    /// Written by the kernel.
    pub ready: u32,
}
/// There is something to read, or the end.
pub const POLL_READ: u32 = 1;
/// There is room to write, or writing would fail at once.
pub const POLL_WRITE: u32 = 2;
/// Nothing more can come or go.
pub const POLL_END: u32 = 4;

/// Each `NAME=value`, ended by a zero byte.
pub const START_ENV: u64 = 0;
/// The program's own path.
pub const START_PROGRAM: u64 = 2;
/// Its words, the name it was started by first, each ended by a zero byte.
pub const START_ARGS: u64 = 3;
/// The folder for the temporary files of whoever the program runs for, a whole path: nobody else's
/// programs may look into it, and it is empty after a restart. `ENOENT`: this system has none.
pub const START_TEMP: u64 = 4;

// Files and folders.
pub const SYS_FILE_RENAME_NEW: u64 = 87;
pub const SYS_FILE_OPEN: u64 = 100;
pub const SYS_FILE_READ: u64 = 101;
pub const SYS_FILE_WRITE: u64 = 102;
pub const SYS_FILE_SEEK: u64 = 103;
pub const SYS_FILE_STAT: u64 = 104;
pub const SYS_PATH_STAT: u64 = 105;
pub const SYS_FILE_SET_LEN: u64 = 106;
pub const SYS_FILE_SYNC: u64 = 107;
pub const SYS_FILE_CLOSE: u64 = 108;
pub const SYS_FILE_DUP: u64 = 109;
/// As the second argument of `SYS_FILE_DUP`: whichever number is free.
pub const FILE_DUP_ANY: u64 = u64::MAX;
pub const SYS_FILE_LIST: u64 = 110;
pub const SYS_FOLDER_MAKE: u64 = 111;
pub const SYS_FOLDER_REMOVE: u64 = 112;
pub const SYS_PATH_RENAME: u64 = 113;
pub const SYS_PATH_REMOVE: u64 = 114;
pub const SYS_FOLDER_GET: u64 = 115;
pub const SYS_FOLDER_SET: u64 = 116;
pub const SYS_FILE_LOCK: u64 = 118;
pub const SYS_FILE_SET_TIMES: u64 = 119;
pub const SYS_FILE_FLAGS: u64 = 120;
pub const SYS_FILE_OPEN_AT: u64 = 140;
pub const SYS_STAT_AT: u64 = 141;
pub const SYS_REMOVE_AT: u64 = 142;
pub const SYS_FOLDER_MAKE_AT: u64 = 143;
pub const SYS_RENAME_AT: u64 = 144;
pub const SYS_VOLUME_STAT: u64 = 145;

// What `SYS_REMOVE_AT` is to remove.
pub const REMOVE_FILE: u64 = 0;
pub const REMOVE_FOLDER: u64 = 1;

// What `SYS_FILE_LOCK` is to do.
pub const FILE_LOCK_SHARED: u64 = 1;
pub const FILE_LOCK_EXCLUSIVE: u64 = 2;
/// The two above, but `EAGAIN` instead of waiting.
pub const FILE_LOCK_TRY_SHARED: u64 = 3;
pub const FILE_LOCK_TRY_EXCLUSIVE: u64 = 4;
pub const FILE_LOCK_UNLOCK: u64 = 5;

/// A flag of `SYS_FILE_FLAGS`: what would wait answers `EAGAIN`.
pub const FILE_FLAG_NOWAIT: u64 = 1;

pub const FILE_O_READ: u64 = 1;
pub const FILE_O_WRITE: u64 = 2;
/// Each write finds the end of the file and writes there, in one step.
pub const FILE_O_APPEND: u64 = 4;
/// Make the file if it is not there.
pub const FILE_O_CREATE: u64 = 8;
/// Make the file; `EEXIST` if there is anything of that name.
pub const FILE_O_CREATE_NEW: u64 = 16;
/// Empty the file.
pub const FILE_O_TRUNCATE: u64 = 32;
/// As an offset: where the handle is.
pub const FILE_AT_POS: u64 = u64::MAX;
pub const FILE_SEEK_START: u64 = 0;
pub const FILE_SEEK_CURRENT: u64 = 1;
pub const FILE_SEEK_END: u64 = 2;

// `FileStat::kind`.
pub const FILE_KIND_FILE: u32 = 0;
pub const FILE_KIND_FOLDER: u32 = 1;
pub const FILE_KIND_PIPE: u32 = 2;
pub const FILE_KIND_CONSOLE: u32 = 3;
pub const FILE_KIND_SOCKET: u32 = 5;

/// What precedes each name that `SYS_FILE_LIST` writes.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ListEntry {
    pub id: u64,
    /// From this record to the next: header, name, and up to 7 bytes to a multiple of 8.
    pub size: u16,
    pub name_len: u16,
    /// As in `FileStat`.
    pub kind: u32,
}

// Sockets. A socket is a handle: reading, writing, closing, duplicating, polling and not waiting
// are the calls above.
pub const SYS_NET_SOCKET: u64 = 121;
pub const SYS_NET_BIND: u64 = 122;
pub const SYS_NET_CONNECT: u64 = 123;
pub const SYS_NET_LISTEN: u64 = 124;
pub const SYS_NET_ACCEPT: u64 = 125;
pub const SYS_NET_SEND: u64 = 126;
pub const SYS_NET_RECV: u64 = 127;
pub const SYS_NET_SHUTDOWN: u64 = 128;
pub const SYS_NET_ADDR: u64 = 129;
pub const SYS_NET_OPTION: u64 = 130;
pub const SYS_NET_GROUP: u64 = 131;
pub const SYS_NET_RESOLVE: u64 = 132;

// `NetAddr::family`; 0 is no address.
pub const NET_V4: u16 = 4;
pub const NET_V6: u16 = 6;
/// TCP.
pub const NET_STREAM: u64 = 1;
/// UDP.
pub const NET_DATAGRAM: u64 = 2;
/// In `NetMsg::flags`: leave what is received where it is.
pub const NET_PEEK: u32 = 1;
/// In `NetMsg::flags`: do not wait, this once.
pub const NET_NOWAIT: u32 = 2;
/// In `NetMsg::got`: the datagram was longer than the buffer, and the rest of it is gone.
pub const NET_CUT: u32 = 1;
// What `SYS_NET_SHUTDOWN` ends; both together end both.
pub const NET_SHUT_READ: u64 = 1;
pub const NET_SHUT_WRITE: u64 = 2;
// Whose address `SYS_NET_ADDR` tells.
pub const NET_ADDR_OWN: u64 = 0;
pub const NET_ADDR_PEER: u64 = 1;
// What `SYS_NET_GROUP` does.
pub const NET_GROUP_JOIN: u64 = 1;
pub const NET_GROUP_LEAVE: u64 = 2;

// The options of `SYS_NET_OPTION`. Those without a word are 0 or 1, or the number their name says.
/// Ask only: the waiting error as a positive errno, 0 for none. Asking clears it.
pub const NET_OPT_ERROR: u64 = 1;
/// Ask only.
pub const NET_OPT_FAMILY: u64 = 2;
/// Ask only.
pub const NET_OPT_KIND: u64 = 3;
/// Ask only.
pub const NET_OPT_LISTENING: u64 = 4;
/// Ask only: bytes that can be read now.
pub const NET_OPT_READABLE: u64 = 5;
/// Nanoseconds, 0 for none.
pub const NET_OPT_READ_TIMEOUT: u64 = 6;
/// Nanoseconds, 0 for none. It bounds a connect too.
pub const NET_OPT_WRITE_TIMEOUT: u64 = 7;
pub const NET_OPT_NODELAY: u64 = 8;
/// Milliseconds, or `NET_LINGER_OFF`. With 0 a close resets the connection.
pub const NET_OPT_LINGER: u64 = 9;
pub const NET_OPT_KEEPALIVE: u64 = 10;
/// Seconds.
pub const NET_OPT_KEEP_IDLE: u64 = 11;
/// Seconds.
pub const NET_OPT_KEEP_EVERY: u64 = 12;
pub const NET_OPT_KEEP_COUNT: u64 = 13;
pub const NET_OPT_TTL_V4: u64 = 14;
pub const NET_OPT_HOPS_V6: u64 = 15;
/// Before the socket is bound.
pub const NET_OPT_ONLY_V6: u64 = 16;
pub const NET_OPT_BROADCAST: u64 = 17;
pub const NET_OPT_GROUP_LOOP_V4: u64 = 18;
pub const NET_OPT_GROUP_TTL_V4: u64 = 19;
pub const NET_OPT_GROUP_IFACE_V4: u64 = 20;
pub const NET_OPT_GROUP_LOOP_V6: u64 = 21;
pub const NET_OPT_GROUP_HOPS_V6: u64 = 22;
pub const NET_OPT_GROUP_IFACE_V6: u64 = 23;
/// Datagram sockets that all have it may be bound to one port.
pub const NET_OPT_SHARE_PORT: u64 = 24;
pub const NET_OPT_RECV_SIZE: u64 = 25;
pub const NET_OPT_SEND_SIZE: u64 = 26;
pub const NET_OPT_TOS_V4: u64 = 27;
pub const NET_LINGER_OFF: u64 = 0xffff_ffff;

/// An address and a port.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct NetAddr {
    pub family: u16,
    pub port: u16,
    pub flow: u32,
    /// As it is written, first part first. An IPv4 address is the first four; the rest is 0.
    pub addr: [u8; 16],
    /// The number of the interface that a link-local IPv6 address belongs to, or 0.
    pub scope: u32,
    pub reserved: u32,
}
/// What `SYS_NET_SEND` and `SYS_NET_RECV` read.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct NetMsg {
    pub buf: u64,
    pub len: u64,
    pub flags: u32,
    /// Written by `SYS_NET_RECV`.
    pub got: u32,
    /// To whom; family 0 is the connected peer. `SYS_NET_RECV` writes who sent it.
    pub addr: NetAddr,
}
/// What `SYS_NET_GROUP` reads: a multicast group, and on which interface. That is an address of its
/// own for IPv4, and `scope` for IPv6; 0 is the kernel's choice.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct NetGroup {
    pub group: NetAddr,
    pub iface: NetAddr,
}

// Errors, as a call returns them.
pub const EPERM: i64 = -1;
pub const ENOENT: i64 = -2;
pub const ESRCH: i64 = -3;
pub const EIO: i64 = -5;
pub const E2BIG: i64 = -7;
pub const ENOEXEC: i64 = -8;
pub const EBADF: i64 = -9;
pub const ECHILD: i64 = -10;
pub const EAGAIN: i64 = -11;
pub const ENOMEM: i64 = -12;
pub const EACCES: i64 = -13;
pub const EFAULT: i64 = -14;
pub const EBUSY: i64 = -16;
pub const EEXIST: i64 = -17;
pub const EXDEV: i64 = -18;
pub const ENODEV: i64 = -19;
pub const ENOTDIR: i64 = -20;
pub const EISDIR: i64 = -21;
pub const EINVAL: i64 = -22;
pub const ENFILE: i64 = -23;
pub const EMFILE: i64 = -24;
pub const ENOTTY: i64 = -25;
pub const ENOSPC: i64 = -28;
pub const ESPIPE: i64 = -29;
pub const EPIPE: i64 = -32;
pub const ERANGE: i64 = -34;
pub const ENAMETOOLONG: i64 = -36;
pub const ENOSYS: i64 = -38;
pub const ENOTEMPTY: i64 = -39;
pub const ENODATA: i64 = -61;
pub const ENOTSOCK: i64 = -88;
pub const EDESTADDRREQ: i64 = -89;
pub const EMSGSIZE: i64 = -90;
pub const ENOTSUP: i64 = -95;
pub const EAFNOSUPPORT: i64 = -97;
pub const EADDRINUSE: i64 = -98;
pub const EADDRNOTAVAIL: i64 = -99;
pub const ENETDOWN: i64 = -100;
pub const ENETUNREACH: i64 = -101;
pub const ECONNABORTED: i64 = -103;
pub const ECONNRESET: i64 = -104;
pub const EISCONN: i64 = -106;
pub const ENOTCONN: i64 = -107;
pub const ETIMEDOUT: i64 = -110;
pub const ECONNREFUSED: i64 = -111;
pub const EHOSTUNREACH: i64 = -113;
pub const EALREADY: i64 = -114;
pub const EINPROGRESS: i64 = -115;

// The arguments page: `[magic u32][argc u32][window u64][argv: argc pointers][0]`, then the
// strings, each ending in a zero byte.
#[cfg(target_arch = "x86_64")]
pub const USER_ARGS_VA: u64 = 0x100_001f_f000;
#[cfg(target_arch = "aarch64")]
pub const USER_ARGS_VA: u64 = 0x78_401f_f000;
pub const USER_ARGS_BYTES: usize = 4096;
pub const ARGS_MAGIC: u32 = u32::from_le_bytes(*b"ARGS");
pub const ARGS_HDR_LEN: usize = 16;
pub const ARGS_MAX: usize = 32;

/// What `SYS_GETINFO` writes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct UserInfo {
    pub pid: u64,
    /// Since boot, `GETINFO_TICK_HZ` a second.
    pub ticks: u64,
}
#[cfg(target_arch = "x86_64")]
pub const GETINFO_TICK_HZ: u64 = 1000;
#[cfg(target_arch = "aarch64")]
pub const GETINFO_TICK_HZ: u64 = 250;

// `SYS_WHOAMI` writes `[uid u32][gid u32][name length u16][home length u16][0 u32][name][home]`.
pub const WHOAMI_HDR_LEN: usize = 16;
pub const WHOAMI_MAX: usize = 526;

/// The most bytes one `SYS_GETRANDOM` gives.
pub const GETRANDOM_MAX: usize = 256;

/// What `SYS_FILE_STAT` and `SYS_PATH_STAT` write. Times are seconds since 1970 and nanoseconds.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FileStat {
    /// `FILE_KIND_FILE` and so on.
    pub kind: u32,
    /// Which of the times are there, and whether an owner is known (`STAT_HAS_`); `STAT_OWNED`.
    pub flags: u32,
    pub size: u64,
    pub id: u64,
    pub modified: u64,
    pub volume: u64,
    pub created: u64,
    pub accessed: u64,
    pub modified_ns: u32,
    pub created_ns: u32,
    pub accessed_ns: u32,
    pub reserved: u32,
}
pub const STAT_HAS_MTIME: u32 = 2;
pub const STAT_HAS_CREATED: u32 = 4;
pub const STAT_HAS_ACCESSED: u32 = 8;
pub const STAT_HAS_OWNER: u32 = 16;
/// The owner is the user the program runs for. Only with `STAT_HAS_OWNER`.
pub const STAT_OWNED: u32 = 32;

/// What `SYS_FILE_SET_TIMES` reads. Times are as in `FileStat`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FileTimes {
    /// Which to set: `STAT_HAS_MTIME`, `STAT_HAS_ACCESSED`. The other stays as it is.
    pub flags: u32,
    pub reserved: u32,
    pub modified: u64,
    pub accessed: u64,
    pub modified_ns: u32,
    pub accessed_ns: u32,
}

/// What `SYS_WALL_TIME` writes: the time since 1970, UTC. The kernel answers also when nobody has
/// told it the time: then it is the time since the machine started, and `flags` says
/// `WALL_NOT_SET`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct WallTime {
    pub secs: u64,
    pub nanos: u32,
    pub flags: u32,
}
pub const WALL_NOT_SET: u32 = 1;

/// What `SYS_RENAME_AT` reads.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct RenameAt {
    pub from_folder: u64,
    pub from_ptr: u64,
    pub from_len: u64,
    pub to_folder: u64,
    pub to_ptr: u64,
    pub to_len: u64,
    pub flags: u32,
    pub reserved: u32,
}
/// `EEXIST` if anything has the new name.
pub const RENAME_NEW: u32 = 1;

/// What `SYS_VOLUME_STAT` writes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct VolumeStat {
    /// Bytes: all, those not in use, and those of them that the caller may use.
    pub total: u64,
    pub free: u64,
    pub available: u64,
    /// As in `FileStat`.
    pub volume: u64,
    pub files_total: u64,
    pub files_free: u64,
    /// The volume gives room to files in pieces of so many bytes.
    pub block: u32,
    /// The most bytes in one name.
    pub name_max: u32,
    pub flags: u32,
    pub reserved: u32,
}
pub const VOLUME_READ_ONLY: u32 = 1;
/// `files_total` and `files_free` are known.
pub const VOLUME_HAS_FILES: u32 = 2;

/// Every call of this crate with the names of its arguments in their order. `calls.rs` cannot pass
/// another number of them, and `abi-check.sh` compares the table with the kernel's.
pub const CALLS: &[(u64, &str, &[&str])] = &[
    (SYS_WRITE, "SYS_WRITE", &["fd", "buf", "len"]),
    (SYS_EXIT, "SYS_EXIT", &["status"]),
    (SYS_YIELD, "SYS_YIELD", &[]),
    (SYS_SLEEP_MS, "SYS_SLEEP_MS", &["ms"]),
    (SYS_GETINFO, "SYS_GETINFO", &["ptr"]),
    (SYS_THREAD_EXIT, "SYS_THREAD_EXIT", &[]),
    (SYS_THREAD_JOIN, "SYS_THREAD_JOIN", &["handle"]),
    (SYS_FUTEX, "SYS_FUTEX", &["uaddr", "op", "val"]),
    (SYS_GETRANDOM, "SYS_GETRANDOM", &["buf", "len"]),
    (SYS_SBRK, "SYS_SBRK", &["increment"]),
    (SYS_WHOAMI, "SYS_WHOAMI", &["buf", "len"]),
    (SYS_TIME, "SYS_TIME", &[]),
    (SYS_KILL, "SYS_KILL", &["pid"]),
    (SYS_WAIT_PID, "SYS_WAIT_PID", &["pid", "out_ptr", "flags"]),
    (SYS_SPAWN_REQ, "SYS_SPAWN_REQ", &["req", "len"]),
    (SYS_PIPE, "SYS_PIPE", &["out"]),
    (SYS_STOP_HANDLE, "SYS_STOP_HANDLE", &[]),
    (SYS_STOP, "SYS_STOP", &["pid"]),
    (SYS_FILE_RENAME_NEW, "SYS_FILE_RENAME_NEW", &["old", "old_len", "new", "new_len"]),
    (SYS_CONSOLE_SIZE, "SYS_CONSOLE_SIZE", &["handle"]),
    (SYS_CONSOLE_SET_SIZE, "SYS_CONSOLE_SET_SIZE", &["pid", "size"]),
    (SYS_WALL_TIME, "SYS_WALL_TIME", &["out_ptr", "len"]),
    (SYS_POLL, "SYS_POLL", &["items", "count", "ns"]),
    (SYS_THREAD_PTR, "SYS_THREAD_PTR", &["op", "value"]),
    (SYS_THREAD_START, "SYS_THREAD_START", &["desc", "len"]),
    (SYS_FUTEX_WAIT_FOR, "SYS_FUTEX_WAIT_FOR", &["addr", "expected", "ns"]),
    (SYS_THREAD_DETACH, "SYS_THREAD_DETACH", &["handle"]),
    (SYS_QUERY_NUM, "SYS_QUERY_NUM", &["what"]),
    (SYS_MAP, "SYS_MAP", &["addr", "len", "prot"]),
    (SYS_UNMAP, "SYS_UNMAP", &["addr", "len"]),
    (SYS_PROTECT, "SYS_PROTECT", &["addr", "len", "prot"]),
    (SYS_MAP_FILE, "SYS_MAP_FILE", &["handle", "offset", "len", "prot"]),
    (SYS_HOST_NAME, "SYS_HOST_NAME", &["buf", "len"]),
    (SYS_FILE_OPEN, "SYS_FILE_OPEN", &["path", "path_len", "flags"]),
    (SYS_FILE_READ, "SYS_FILE_READ", &["handle", "buf", "len", "offset"]),
    (SYS_FILE_WRITE, "SYS_FILE_WRITE", &["handle", "buf", "len", "offset"]),
    (SYS_FILE_SEEK, "SYS_FILE_SEEK", &["handle", "offset", "whence"]),
    (SYS_FILE_STAT, "SYS_FILE_STAT", &["handle", "out", "len"]),
    (SYS_PATH_STAT, "SYS_PATH_STAT", &["path", "path_len", "out", "len"]),
    (SYS_FILE_SET_LEN, "SYS_FILE_SET_LEN", &["handle", "len"]),
    (SYS_FILE_SYNC, "SYS_FILE_SYNC", &["handle"]),
    (SYS_FILE_CLOSE, "SYS_FILE_CLOSE", &["handle"]),
    (SYS_FILE_DUP, "SYS_FILE_DUP", &["handle", "onto"]),
    (SYS_FILE_LIST, "SYS_FILE_LIST", &["handle", "buf", "len"]),
    (SYS_FOLDER_MAKE, "SYS_FOLDER_MAKE", &["path", "path_len"]),
    (SYS_FOLDER_REMOVE, "SYS_FOLDER_REMOVE", &["path", "path_len"]),
    (SYS_PATH_RENAME, "SYS_PATH_RENAME", &["from", "from_len", "to", "to_len"]),
    (SYS_PATH_REMOVE, "SYS_PATH_REMOVE", &["path", "path_len"]),
    (SYS_FOLDER_GET, "SYS_FOLDER_GET", &["buf", "len"]),
    (SYS_FOLDER_SET, "SYS_FOLDER_SET", &["path", "path_len"]),
    (SYS_FILE_LOCK, "SYS_FILE_LOCK", &["handle", "op"]),
    (SYS_FILE_SET_TIMES, "SYS_FILE_SET_TIMES", &["handle", "times", "FILE_TIMES_LEN"]),
    (SYS_FILE_FLAGS, "SYS_FILE_FLAGS", &["handle", "mask", "value"]),
    (SYS_FILE_OPEN_AT, "SYS_FILE_OPEN_AT", &["folder", "name", "len", "flags"]),
    (SYS_STAT_AT, "SYS_STAT_AT", &["folder", "name", "len", "out"]),
    (SYS_REMOVE_AT, "SYS_REMOVE_AT", &["folder", "name", "len", "what"]),
    (SYS_FOLDER_MAKE_AT, "SYS_FOLDER_MAKE_AT", &["folder", "name", "len"]),
    (SYS_RENAME_AT, "SYS_RENAME_AT", &["req", "size"]),
    (SYS_VOLUME_STAT, "SYS_VOLUME_STAT", &["handle", "out", "size"]),
    (SYS_START_INFO, "SYS_START_INFO", &["which", "buf", "len"]),
    (SYS_NET_SOCKET, "SYS_NET_SOCKET", &["family", "kind"]),
    (SYS_NET_BIND, "SYS_NET_BIND", &["handle", "addr", "len"]),
    (SYS_NET_CONNECT, "SYS_NET_CONNECT", &["handle", "addr", "len"]),
    (SYS_NET_LISTEN, "SYS_NET_LISTEN", &["handle", "backlog"]),
    (SYS_NET_ACCEPT, "SYS_NET_ACCEPT", &["handle", "addr", "len"]),
    (SYS_NET_SEND, "SYS_NET_SEND", &["handle", "msg", "len"]),
    (SYS_NET_RECV, "SYS_NET_RECV", &["handle", "msg", "len"]),
    (SYS_NET_SHUTDOWN, "SYS_NET_SHUTDOWN", &["handle", "how"]),
    (SYS_NET_ADDR, "SYS_NET_ADDR", &["handle", "which", "out", "len"]),
    (SYS_NET_OPTION, "SYS_NET_OPTION", &["handle", "option", "set", "value"]),
    (SYS_NET_GROUP, "SYS_NET_GROUP", &["handle", "op", "group", "len"]),
    (SYS_NET_RESOLVE, "SYS_NET_RESOLVE", &["name", "name_len", "out", "count"]),
];
