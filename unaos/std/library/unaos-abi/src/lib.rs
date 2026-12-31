//! The part of the UnaOS system call interface that `std` uses: numbers, flags and memory layouts.
//!
//! A call puts its number in `rax` and its arguments in `rdi`, `rsi`, `rdx` and `r10`, and its
//! answer in `rax`: zero or more for success, one of the errors below for failure.

#![no_std]

// System call numbers.
pub const SYS_WRITE: u64 = 1;
pub const SYS_EXIT: u64 = 2;
pub const SYS_YIELD: u64 = 4;
pub const SYS_SLEEP_MS: u64 = 5;
pub const SYS_GETINFO: u64 = 7;
pub const SYS_INPUT_POLL: u64 = 27;
pub const SYS_INPUT_WAIT: u64 = 28;
pub const SYS_STAT: u64 = 55;
pub const SYS_GETRANDOM: u64 = 56;
pub const SYS_SBRK: u64 = 58;
pub const SYS_PATH_READ: u64 = 59;
pub const SYS_PATH_WRITE: u64 = 60;
pub const SYS_WHOAMI: u64 = 61;
pub const SYS_TIME: u64 = 63;
pub const SYS_SPAWN_PATH: u64 = 68;
pub const SYS_PIPE_READ: u64 = 70;
pub const SYS_PIPE_WRITE: u64 = 71;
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
pub const ENODEV: i64 = -19;
pub const ENOTDIR: i64 = -20;
pub const EISDIR: i64 = -21;
pub const EINVAL: i64 = -22;
pub const ENOSPC: i64 = -28;
pub const EPIPE: i64 = -32;
pub const ERANGE: i64 = -34;
pub const ENOSYS: i64 = -38;
pub const ENODATA: i64 = -61;
pub const ENOTSUP: i64 = -95;
pub const ECONNRESET: i64 = -104;
pub const ENOTCONN: i64 = -107;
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

// An input event: its type, and in the low 32 bits what it carries.
pub const INPUT_EV_TYPE_SHIFT: u32 = 48;
pub const INPUT_EV_TYPE_MASK: u64 = 0xFF;
/// Carries a byte.
pub const INPUT_EV_KEY_DOWN: u64 = 1;
/// Carries a character of 0x80 or above.
pub const INPUT_EV_CHAR: u64 = 13;
/// The byte that ends a program's input.
pub const KEY_EOT: u8 = 0x04;

/// What `SYS_STAT` writes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct UserStat {
    /// 0 for a file, 1 for a folder.
    pub kind: u32,
    pub flags: u32,
    pub size: u64,
    pub id: u64,
    /// Seconds since 1970, if `flags` has `STAT_HAS_MTIME`.
    pub mtime: u64,
}
pub const STAT_HAS_MTIME: u32 = 2;

// `SYS_PATH_READ` and `SYS_PATH_WRITE` take `[path length u16][flags u16][0 u32][offset
// u64][path][data]`.
pub const PATH_IO_HDR_LEN: usize = 16;
pub const PATH_IO_PATH_MAX: usize = 255;
pub const PATH_IO_MAX: usize = 32768;
/// Create the file, or empty it.
pub const PATH_W_TRUNC: u16 = 1 << 0;
pub const PATH_W_UNLINK: u16 = 1 << 2;
/// Read a folder's names, one a line, folders ending in `/`.
pub const PATH_R_LIST: u16 = 1 << 3;
/// Rename to the path given as data. Never replaces.
pub const PATH_W_RENAME: u16 = 1 << 4;

/// One word of a `SYS_SPAWN_PATH` argument table.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SpawnArg {
    pub ptr: u64,
    pub len: u64,
}
pub const SPAWN_ARG_MAX: usize = 255;
pub const SPAWN_ARGC_MASK: u64 = 0xffff_ffff;
/// Beside the argument count: give the caller a pipe to the child.
pub const SPAWN_PIPE: u64 = 1 << 32;
/// How much unread output the kernel keeps for a pipe.
pub const PIPE_RING_BYTES: usize = 65536;
