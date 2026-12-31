//! The part of the UnaOS system call interface that `std` uses: numbers, flags and memory layouts.
//!
//! A call puts its number in `rax` and its arguments in `rdi`, `rsi`, `rdx` and `r10`, and its
//! answer in `rax`: zero or more for success, one of the errors below for failure.

#![no_std]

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

/// What `SYS_THREAD_START` reads.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ThreadStart {
    /// Entered with `arg` in rdi and `sp` in rsp.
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

// Children and pipes.
pub const SYS_SPAWN_REQ: u64 = 83;
pub const SYS_PIPE: u64 = 84;
pub const SYS_STOP_HANDLE: u64 = 85;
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
}
/// The most that a child's words and variables may be together, each with a zero byte at its end.
pub const SPAWN_BYTES_MAX: usize = 2 * 1024 * 1024;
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

/// Each `NAME=value`, ended by a zero byte.
pub const START_ENV: u64 = 0;
/// The program's own path.
pub const START_PROGRAM: u64 = 2;
/// Its words, the name it was started by first, each ended by a zero byte.
pub const START_ARGS: u64 = 3;

// Files and folders.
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
pub const FILE_KIND_CONSOLE: u32 = 3;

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
pub const EMFILE: i64 = -24;
pub const ENOSPC: i64 = -28;
pub const ESPIPE: i64 = -29;
pub const EPIPE: i64 = -32;
pub const ERANGE: i64 = -34;
pub const ENAMETOOLONG: i64 = -36;
pub const ENOSYS: i64 = -38;
pub const ENOTEMPTY: i64 = -39;
pub const ENODATA: i64 = -61;
pub const ENOTSUP: i64 = -95;
pub const ECONNRESET: i64 = -104;
pub const ENOTCONN: i64 = -107;
pub const ETIMEDOUT: i64 = -110;
pub const ECONNREFUSED: i64 = -111;
pub const EINPROGRESS: i64 = -115;

// The arguments page: `[magic u32][argc u32][window u64][argv: argc pointers][0]`, then the
// strings, each ending in a zero byte.
#[cfg(target_arch = "x86_64")]
pub const USER_ARGS_VA: u64 = 0x100_001f_f000;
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
    /// Which of the times are there (`STAT_HAS_`).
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

/// Every call of this crate and how many arguments it has. `calls.rs` cannot pass another number
/// of them, and `abi-check.sh` compares the table with the kernel's.
pub const CALLS: &[(u64, &str, u8)] = &[
    (SYS_WRITE, "SYS_WRITE", 3),
    (SYS_EXIT, "SYS_EXIT", 1),
    (SYS_YIELD, "SYS_YIELD", 0),
    (SYS_SLEEP_MS, "SYS_SLEEP_MS", 1),
    (SYS_GETINFO, "SYS_GETINFO", 1),
    (SYS_THREAD_EXIT, "SYS_THREAD_EXIT", 0),
    (SYS_THREAD_JOIN, "SYS_THREAD_JOIN", 1),
    (SYS_FUTEX, "SYS_FUTEX", 3),
    (SYS_GETRANDOM, "SYS_GETRANDOM", 2),
    (SYS_SBRK, "SYS_SBRK", 1),
    (SYS_WHOAMI, "SYS_WHOAMI", 2),
    (SYS_TIME, "SYS_TIME", 0),
    (SYS_KILL, "SYS_KILL", 1),
    (SYS_WAIT_PID, "SYS_WAIT_PID", 3),
    (SYS_SPAWN_REQ, "SYS_SPAWN_REQ", 2),
    (SYS_PIPE, "SYS_PIPE", 1),
    (SYS_STOP_HANDLE, "SYS_STOP_HANDLE", 0),
    (SYS_POLL, "SYS_POLL", 3),
    (SYS_THREAD_PTR, "SYS_THREAD_PTR", 2),
    (SYS_THREAD_START, "SYS_THREAD_START", 2),
    (SYS_FUTEX_WAIT_FOR, "SYS_FUTEX_WAIT_FOR", 3),
    (SYS_THREAD_DETACH, "SYS_THREAD_DETACH", 1),
    (SYS_QUERY_NUM, "SYS_QUERY_NUM", 1),
    (SYS_MAP, "SYS_MAP", 3),
    (SYS_UNMAP, "SYS_UNMAP", 2),
    (SYS_PROTECT, "SYS_PROTECT", 3),
    (SYS_MAP_FILE, "SYS_MAP_FILE", 4),
    (SYS_FILE_OPEN, "SYS_FILE_OPEN", 3),
    (SYS_FILE_READ, "SYS_FILE_READ", 4),
    (SYS_FILE_WRITE, "SYS_FILE_WRITE", 4),
    (SYS_FILE_SEEK, "SYS_FILE_SEEK", 3),
    (SYS_FILE_STAT, "SYS_FILE_STAT", 3),
    (SYS_PATH_STAT, "SYS_PATH_STAT", 4),
    (SYS_FILE_SET_LEN, "SYS_FILE_SET_LEN", 2),
    (SYS_FILE_SYNC, "SYS_FILE_SYNC", 1),
    (SYS_FILE_CLOSE, "SYS_FILE_CLOSE", 1),
    (SYS_FILE_DUP, "SYS_FILE_DUP", 2),
    (SYS_FILE_LIST, "SYS_FILE_LIST", 3),
    (SYS_FOLDER_MAKE, "SYS_FOLDER_MAKE", 2),
    (SYS_FOLDER_REMOVE, "SYS_FOLDER_REMOVE", 2),
    (SYS_PATH_RENAME, "SYS_PATH_RENAME", 4),
    (SYS_PATH_REMOVE, "SYS_PATH_REMOVE", 2),
    (SYS_FOLDER_GET, "SYS_FOLDER_GET", 2),
    (SYS_FOLDER_SET, "SYS_FOLDER_SET", 2),
    (SYS_START_INFO, "SYS_START_INFO", 3),
];
