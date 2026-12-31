//! The calls themselves, each a function that puts its arguments where the kernel wants them.
//!
//! Every answer is the kernel's: zero or more, or an error of this crate. A kernel that does not
//! have a call yet answers `ENOSYS`. Paths are UTF-8; one that does not begin with `/` begins in
//! the current folder. Times are in nanoseconds, with `FUTEX_FOREVER` for none. A handle names a
//! file, a folder, one end of a pipe, the console or a socket; a program starts with 0 its input, 1
//! its output and 2 its error output.

use crate::*;

/// How many arguments a call has.
const fn args_of(number: u64) -> usize {
    let mut i = 0;
    while CALLS[i].0 != number {
        i += 1;
    }
    CALLS[i].2.len()
}

/// One UnaOS call: `N` with `ARGS` arguments, which must be as many as `CALLS` says.
///
/// # Safety
/// Pointer arguments are valid for what the call does with them.
#[inline]
unsafe fn call<const N: u64, const ARGS: usize>(args: [u64; ARGS]) -> i64 {
    const { assert!(args_of(N) == ARGS) };
    let mut a = [0; 4];
    a[..ARGS].copy_from_slice(&args);
    // SAFETY: the caller's.
    unsafe { arch::call(N, a) }
}

fn path_call<const N: u64>(path: &str) -> i64 {
    // SAFETY: `path` is readable for its length.
    unsafe { call::<N, 2>([path.as_ptr() as u64, path.len() as u64]) }
}

// ---- children and pipes ----

/// Start a program. Its pid. It has duplicates of the three handles of `stdio` as its 0, 1 and 2,
/// those of `extra`, and no others, and all that concerns it is in place before it runs.
///
/// # Safety
/// What `req` points to is readable.
pub unsafe fn spawn(req: &SpawnReq) -> i64 {
    let len = if req.extra_len == 0 { SPAWN_REQ_LEN_1 } else { size_of::<SpawnReq>() };
    // SAFETY: the caller answers for what is in it.
    unsafe { call::<SYS_SPAWN_REQ, 2>([req as *const _ as u64, len as u64]) }
}

/// How a child ended, into `out`. With `WAIT_NOHANG`, `EAGAIN` while it runs.
pub fn wait_pid(pid: u64, out: &mut WaitStatus, flags: u64) -> i64 {
    // SAFETY: `out` is a writable WaitStatus.
    unsafe { call::<SYS_WAIT_PID, 3>([pid, out as *mut _ as u64, flags]) }
}

/// Stop a child. Its pid is nobody else's until `wait_pid` has collected it.
pub fn kill(pid: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_KILL, 1>([pid]) }
}

/// Ask a child, and every program that comes from it, to stop. Those with a `stop_handle` are told;
/// the others are ended.
pub fn stop(pid: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_STOP, 1>([pid]) }
}

/// A handle on which the kernel says that this program was asked to stop, by Ctrl-C or `stop`: for
/// each time one record of 8 bytes to read, its number from 1 up. `poll` waits for it too. A
/// program without one is ended instead, also after it has closed the last.
pub fn stop_handle() -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_STOP_HANDLE, 0>([]) }
}

/// Make a pipe: its read handle, then its write handle, into `out`. Reading waits for a byte, and
/// ends when every duplicate of the write handle is closed. Writing waits for room, and is `EPIPE`
/// when every duplicate of the read handle is closed.
pub fn pipe(out: &mut [u64; 2]) -> i64 {
    // SAFETY: `out` is writable.
    unsafe { call::<SYS_PIPE, 1>([out.as_mut_ptr() as u64]) }
}

/// Wait until one of `items` is ready. How many are; 0 is the timeout.
pub fn poll(items: &mut [PollItem], timeout: u64) -> i64 {
    // SAFETY: `items` is writable.
    unsafe { call::<SYS_POLL, 3>([items.as_mut_ptr() as u64, items.len() as u64, timeout]) }
}

/// How many characters the console has in a line, and in the upper half how many lines; 0 is not
/// known. `ENOTTY` if `handle` is not the console, or is one whose output goes to a program that
/// has not said how large it is: `stat` says that that is a pipe.
pub fn console_size(handle: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_CONSOLE_SIZE, 1>([handle]) }
}

/// Say that this program shows what its children write, and how large it is, as `console_size`
/// answers it to them. `pid` is a running child, or 0 for all that are started from now on. Size 0
/// with `pid` 0 takes it back. A program cannot say it for itself.
pub fn console_set_size(pid: u64, size: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_CONSOLE_SET_SIZE, 2>([pid, size]) }
}

/// What the program was started with (`START_`). The whole length, of which `out` gets what it
/// holds.
pub fn start_info(what: u64, out: &mut [u8]) -> i64 {
    // SAFETY: `out` is writable for its length.
    unsafe { call::<SYS_START_INFO, 3>([what, out.as_mut_ptr() as u64, out.len() as u64]) }
}

/// The older way to write to the console: text only.
pub fn write_console(text: &[u8]) -> i64 {
    // SAFETY: `text` is readable for its length.
    unsafe { call::<SYS_WRITE, 3>([1, text.as_ptr() as u64, text.len() as u64]) }
}

// ---- time, chance, the user ----

pub fn sleep_ms(ms: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_SLEEP_MS, 1>([ms]) }
}

/// Seconds since 1970. `EAGAIN` if the machine's clock was not set.
pub fn time() -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_TIME, 0>([]) }
}

/// The time since 1970, and whether the machine's clock was set.
pub fn wall_time(out: &mut WallTime) -> i64 {
    let len = size_of::<WallTime>() as u64;
    // SAFETY: `out` is writable for the length given.
    unsafe { call::<SYS_WALL_TIME, 2>([out as *mut _ as u64, len]) }
}

pub fn get_info(out: &mut UserInfo) -> i64 {
    // SAFETY: `out` is a writable UserInfo.
    unsafe { call::<SYS_GETINFO, 1>([out as *mut _ as u64]) }
}

/// Random bytes, at most `GETRANDOM_MAX`. How many.
pub fn get_random(out: &mut [u8]) -> i64 {
    // SAFETY: `out` is writable for its length.
    unsafe { call::<SYS_GETRANDOM, 2>([out.as_mut_ptr() as u64, out.len() as u64]) }
}

/// The user's record (`WHOAMI_HDR_LEN`). `ENOENT` without a login.
pub fn who_am_i(out: &mut [u8]) -> i64 {
    // SAFETY: `out` is writable for its length.
    unsafe { call::<SYS_WHOAMI, 2>([out.as_mut_ptr() as u64, out.len() as u64]) }
}

/// The machine's name, never empty. The whole length, of which `out` gets what it holds.
pub fn host_name(out: &mut [u8]) -> i64 {
    // SAFETY: `out` is writable for its length.
    unsafe { call::<SYS_HOST_NAME, 2>([out.as_mut_ptr() as u64, out.len() as u64]) }
}

// ---- threads and memory ----

/// Set the calling thread's thread pointer: the FS base on x86_64, TPIDR_EL0 on aarch64.
///
/// # Safety
/// Code of this program that uses thread-local data finds it there.
pub unsafe fn set_thread_pointer(tp: u64) -> i64 {
    // SAFETY: the caller's.
    unsafe { call::<SYS_THREAD_PTR, 2>([THREAD_PTR_SET, tp]) }
}

/// Start a thread. A handle for `thread_join` or `thread_detach`.
///
/// # Safety
/// `start` describes memory that is the thread's alone.
pub unsafe fn thread_start(start: &ThreadStart) -> i64 {
    let len = size_of::<ThreadStart>() as u64;
    // SAFETY: the caller's.
    unsafe { call::<SYS_THREAD_START, 2>([start as *const _ as u64, len]) }
}

/// Wait until the thread has ended and its memory is unmapped.
pub fn thread_join(thread: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_THREAD_JOIN, 1>([thread]) }
}

/// Give the handle up: the thread goes on, and nobody will join it.
pub fn thread_detach(thread: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_THREAD_DETACH, 1>([thread]) }
}

/// End the calling thread. Comes back only as an error.
pub fn thread_exit() -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_THREAD_EXIT, 0>([]) }
}

/// End the program, every thread of it. Comes back only as an error.
pub fn exit(code: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_EXIT, 1>([code]) }
}

/// Sleep if the word is `expected`. 0 when woken, perhaps for no reason; `EAGAIN` if the word was
/// different; `ETIMEDOUT`.
///
/// # Safety
/// `word` is mapped for the length of the call.
pub unsafe fn futex_wait(word: *const u32, expected: u32, timeout: u64) -> i64 {
    // SAFETY: the caller's.
    unsafe { call::<SYS_FUTEX_WAIT_FOR, 3>([word as u64, expected as u64, timeout]) }
}

/// Wake at most `count` that sleep at `word`. How many. The word is not touched, and may be gone.
pub fn futex_wake(word: *const u32, count: u64) -> i64 {
    // SAFETY: the kernel only looks for sleepers by this address.
    unsafe { call::<SYS_FUTEX, 3>([word as u64, FUTEX_WAKE, count]) }
}

pub fn yield_now() -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_YIELD, 0>([]) }
}

/// Lengthen the program's old heap, which only grows. Where it ended before.
pub fn grow_heap(len: usize) -> i64 {
    // SAFETY: new memory touches none the program already has.
    unsafe { call::<SYS_SBRK, 1>([len as u64]) }
}

/// New zeroed memory of whole pages, where the kernel likes. Its address.
pub fn map(len: usize, prot: u64) -> i64 {
    // SAFETY: new memory touches none the program already has.
    unsafe { call::<SYS_MAP, 3>([0, len as u64, prot]) }
}

/// Give back whole pages that `map` gave: any of them, and across the border of two maps that lie
/// side by side.
///
/// # Safety
/// Nothing uses them any more.
pub unsafe fn unmap(at: usize, len: usize) -> i64 {
    // SAFETY: the caller's.
    unsafe { call::<SYS_UNMAP, 2>([at as u64, len as u64]) }
}

/// Change what may be done with whole pages that `map` gave.
///
/// # Safety
/// Nothing uses them in a way that is no longer allowed.
pub unsafe fn protect(at: usize, len: usize, prot: u64) -> i64 {
    // SAFETY: the caller's.
    unsafe { call::<SYS_PROTECT, 3>([at as u64, len as u64, prot]) }
}

/// Memory with a file's bytes from `offset`, a multiple of `PAGE`. After the file's end they are
/// zeros to the end of the page, and `EINVAL` beyond. With `PROT_WRITE` the changes are this
/// program's alone. Its address; `unmap` and `protect` are for it too, and it outlives the handle.
pub fn map_file(handle: u64, offset: u64, len: usize, prot: u64) -> i64 {
    // SAFETY: new memory touches none the program already has.
    unsafe { call::<SYS_MAP_FILE, 4>([handle, offset, len as u64, prot]) }
}

/// One number the kernel knows (`QUERY_`).
pub fn query_num(what: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_QUERY_NUM, 1>([what]) }
}

// ---- handles ----

/// Open a file (`FILE_O_`), or with `FILE_O_READ` alone a folder. A handle at position 0, which
/// stays with the object whatever becomes of its name.
pub fn open(path: &str, flags: u64) -> i64 {
    // SAFETY: `path` is readable for its length.
    unsafe { call::<SYS_FILE_OPEN, 3>([path.as_ptr() as u64, path.len() as u64, flags]) }
}

/// Read at `offset`, or with `FILE_AT_POS` where the handle is, which then moves. How many bytes;
/// 0 is the end.
///
/// # Safety
/// `buf` is writable for `len`.
pub unsafe fn read(handle: u64, buf: *mut u8, len: usize, offset: u64) -> i64 {
    // SAFETY: the caller's.
    unsafe { call::<SYS_FILE_READ, 4>([handle, buf as u64, len as u64, offset]) }
}

/// Write, as `read` reads. Any bytes, to the console too. How many bytes, at least one. A handle
/// opened with `FILE_O_APPEND` writes at the end whatever the offset is.
pub fn write(handle: u64, buf: &[u8], offset: u64) -> i64 {
    // SAFETY: `buf` is readable for its length.
    unsafe { call::<SYS_FILE_WRITE, 4>([handle, buf.as_ptr() as u64, buf.len() as u64, offset]) }
}

/// Move the position (`FILE_SEEK_`). The new one.
pub fn seek(handle: u64, offset: i64, from: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_FILE_SEEK, 3>([handle, offset as u64, from]) }
}

pub fn stat(handle: u64, out: &mut FileStat) -> i64 {
    // SAFETY: `out` is a writable FileStat.
    unsafe {
        call::<SYS_FILE_STAT, 3>([handle, out as *mut _ as u64, size_of::<FileStat>() as u64])
    }
}

pub fn path_stat(path: &str, out: &mut FileStat) -> i64 {
    // SAFETY: `path` is readable for its length and `out` is a writable FileStat.
    unsafe {
        call::<SYS_PATH_STAT, 4>([
            path.as_ptr() as u64,
            path.len() as u64,
            out as *mut _ as u64,
            size_of::<FileStat>() as u64,
        ])
    }
}

/// Cut the file, or lengthen it with zeros. The position stays.
pub fn set_len(handle: u64, len: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_FILE_SET_LEN, 2>([handle, len]) }
}

/// Come back when the file's bytes and size are on the disk. 1 if this kind of disk does not say
/// so, and all that is known is that it has them.
pub fn sync(handle: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_FILE_SYNC, 1>([handle]) }
}

/// Lock the file that `handle` is, or give the lock back: `FILE_LOCK_*`, `FILE_LOCK_TRY_*` and
/// `FILE_LOCK_UNLOCK`. The lock belongs to what is open, so duplicates share it, and it ends with
/// the last of them. It hinders nothing but other locks.
pub fn lock(handle: u64, op: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_FILE_LOCK, 2>([handle, op]) }
}

/// Set those of a file's or a folder's times that `times.flags` names. The answer is the flags of
/// those that the volume keeps.
pub fn set_times(handle: u64, times: &FileTimes) -> i64 {
    let len = size_of::<FileTimes>() as u64;
    // SAFETY: `times` is a readable FileTimes.
    unsafe { call::<SYS_FILE_SET_TIMES, 3>([handle, times as *const _ as u64, len]) }
}

/// Give the flags of `handle` that `mask` names the values they have in `value`. They are this
/// handle's alone: a duplicate starts without any. The answer is the flags it had.
pub fn flags(handle: u64, mask: u64, value: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_FILE_FLAGS, 3>([handle, mask, value]) }
}

pub fn close(handle: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_FILE_CLOSE, 1>([handle]) }
}

/// A second handle for the same open object, with the same position.
pub fn dup(handle: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_FILE_DUP, 2>([handle, FILE_DUP_ANY]) }
}

/// The same, but under the number `onto`, which is the answer. What was open there is closed.
pub fn dup_onto(handle: u64, onto: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_FILE_DUP, 2>([handle, onto]) }
}

/// The next names of a folder, as whole `ListEntry` records. The bytes written; 0 is the end.
pub fn list(handle: u64, out: &mut [u8]) -> i64 {
    // SAFETY: `out` is writable for its length.
    unsafe { call::<SYS_FILE_LIST, 3>([handle, out.as_mut_ptr() as u64, out.len() as u64]) }
}

pub fn make_folder(path: &str) -> i64 {
    path_call::<SYS_FOLDER_MAKE>(path)
}

/// Remove an empty folder.
pub fn remove_folder(path: &str) -> i64 {
    path_call::<SYS_FOLDER_REMOVE>(path)
}

/// Remove a file.
pub fn remove(path: &str) -> i64 {
    path_call::<SYS_PATH_REMOVE>(path)
}

/// The program's current folder, for all its threads. The whole length, of which `out` gets what it
/// holds.
pub fn cwd(out: &mut [u8]) -> i64 {
    // SAFETY: `out` is writable for its length.
    unsafe { call::<SYS_FOLDER_GET, 2>([out.as_mut_ptr() as u64, out.len() as u64]) }
}

pub fn set_cwd(path: &str) -> i64 {
    path_call::<SYS_FOLDER_SET>(path)
}

fn rename_call<const N: u64>(from: &str, to: &str) -> i64 {
    // SAFETY: both are readable for their lengths.
    unsafe {
        call::<N, 4>([from.as_ptr() as u64, from.len() as u64, to.as_ptr() as u64, to.len() as u64])
    }
}

/// Rename, in one step. A file `to` is replaced, and so is an empty folder by a folder. A name
/// renamed to itself stays.
pub fn rename(from: &str, to: &str) -> i64 {
    rename_call::<SYS_PATH_RENAME>(from, to)
}

/// Rename, unless there is anything named `to`, `from` itself included: then `EEXIST`, and nothing
/// changes. Nothing can take the name between the look and the renaming.
pub fn rename_new(from: &str, to: &str) -> i64 {
    rename_call::<SYS_FILE_RENAME_NEW>(from, to)
}

// ---- from a folder's handle ----
//
// `folder` is the folder itself, whatever it is called by now. `name` is one name or several with
// `/` between them, none of them empty, `.` or `..`, or it is `EINVAL`. The whole of it may be
// empty in `open_at` and `stat_at`: that is the folder itself.

/// Open, as `open` does.
pub fn open_at(folder: u64, name: &str, flags: u64) -> i64 {
    // SAFETY: `name` is readable for its length.
    unsafe { call::<SYS_FILE_OPEN_AT, 4>([folder, name.as_ptr() as u64, name.len() as u64, flags]) }
}

pub fn stat_at(folder: u64, name: &str, out: &mut FileStat) -> i64 {
    // SAFETY: `name` is readable for its length and `out` is a writable FileStat.
    unsafe {
        call::<SYS_STAT_AT, 4>([
            folder,
            name.as_ptr() as u64,
            name.len() as u64,
            out as *mut _ as u64,
        ])
    }
}

/// Remove a file (`REMOVE_FILE`) or an empty folder (`REMOVE_FOLDER`).
pub fn remove_at(folder: u64, name: &str, what: u64) -> i64 {
    // SAFETY: `name` is readable for its length.
    unsafe { call::<SYS_REMOVE_AT, 4>([folder, name.as_ptr() as u64, name.len() as u64, what]) }
}

pub fn make_folder_at(folder: u64, name: &str) -> i64 {
    // SAFETY: `name` is readable for its length.
    unsafe { call::<SYS_FOLDER_MAKE_AT, 3>([folder, name.as_ptr() as u64, name.len() as u64]) }
}

/// Rename from one folder to another or in the same one, as `rename` does, or with `RENAME_NEW` as
/// `rename_new`.
pub fn rename_at(from_folder: u64, from: &str, to_folder: u64, to: &str, flags: u32) -> i64 {
    let req = RenameAt {
        from_folder,
        from_ptr: from.as_ptr() as u64,
        from_len: from.len() as u64,
        to_folder,
        to_ptr: to.as_ptr() as u64,
        to_len: to.len() as u64,
        flags,
        reserved: 0,
    };
    // SAFETY: `req` is a readable RenameAt, and both names are readable for their lengths.
    unsafe { call::<SYS_RENAME_AT, 2>([&raw const req as u64, size_of::<RenameAt>() as u64]) }
}

/// What there is to say of the volume that holds the file or folder `handle`.
pub fn volume_stat(handle: u64, out: &mut VolumeStat) -> i64 {
    let len = size_of::<VolumeStat>() as u64;
    // SAFETY: `out` is a writable VolumeStat.
    unsafe { call::<SYS_VOLUME_STAT, 3>([handle, out as *mut _ as u64, len]) }
}

// ---- sockets ----

/// A new socket, `NET_STREAM` or `NET_DATAGRAM`.
pub fn net_socket(family: u16, kind: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_NET_SOCKET, 2>([family.into(), kind]) }
}

/// Give a socket its own address. Port 0 is one that is free.
pub fn net_bind(handle: u64, addr: &NetAddr) -> i64 {
    // SAFETY: `addr` is readable for the length given.
    unsafe {
        call::<SYS_NET_BIND, 3>([handle, addr as *const _ as u64, size_of::<NetAddr>() as u64])
    }
}

/// Connect a stream, and wait for it. On a handle that does not wait the answer is how it went, if
/// the kernel knows that at once, or `EINPROGRESS`: then the socket can be written when it is
/// known, and `NET_OPT_ERROR` tells how it went. A datagram socket only remembers the address; of
/// family 0 it forgets it.
pub fn net_connect(handle: u64, addr: &NetAddr) -> i64 {
    // SAFETY: `addr` is readable for the length given.
    unsafe {
        call::<SYS_NET_CONNECT, 3>([handle, addr as *const _ as u64, size_of::<NetAddr>() as u64])
    }
}

/// Let others connect to a stream socket. Up to `backlog` of them wait for `net_accept`.
pub fn net_listen(handle: u64, backlog: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_NET_LISTEN, 2>([handle, backlog]) }
}

/// The next connection to a listening socket, a new handle, and who it is.
pub fn net_accept(handle: u64, peer: &mut NetAddr) -> i64 {
    // SAFETY: `peer` is writable for the length given.
    unsafe {
        call::<SYS_NET_ACCEPT, 3>([handle, peer as *mut _ as u64, size_of::<NetAddr>() as u64])
    }
}

/// Send what `msg` says. How many bytes: all of a datagram, even of an empty one.
///
/// # Safety
/// `msg.buf` is readable for `msg.len` bytes.
pub unsafe fn net_send(handle: u64, msg: &NetMsg) -> i64 {
    // SAFETY: the caller's; `msg` is readable for the length given.
    unsafe { call::<SYS_NET_SEND, 3>([handle, msg as *const _ as u64, size_of::<NetMsg>() as u64]) }
}

/// Receive into what `msg` says. How many bytes.
///
/// # Safety
/// `msg.buf` is writable for `msg.len` bytes.
pub unsafe fn net_recv(handle: u64, msg: &mut NetMsg) -> i64 {
    // SAFETY: the caller's; `msg` is readable and writable for the length given.
    unsafe { call::<SYS_NET_RECV, 3>([handle, msg as *mut _ as u64, size_of::<NetMsg>() as u64]) }
}

/// End one direction of a connection, or both.
pub fn net_shutdown(handle: u64, how: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_NET_SHUTDOWN, 2>([handle, how]) }
}

/// The address of the socket (`NET_ADDR_OWN`) or of its peer (`NET_ADDR_PEER`).
pub fn net_addr(handle: u64, which: u64, out: &mut NetAddr) -> i64 {
    // SAFETY: `out` is writable for the length given.
    unsafe {
        call::<SYS_NET_ADDR, 4>([handle, which, out as *mut _ as u64, size_of::<NetAddr>() as u64])
    }
}

/// The value of one of the `NET_OPT_`.
pub fn net_option(handle: u64, option: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_NET_OPTION, 4>([handle, option, 0, 0]) }
}

/// Set one of the `NET_OPT_`.
pub fn net_set_option(handle: u64, option: u64, value: u64) -> i64 {
    // SAFETY: no pointers.
    unsafe { call::<SYS_NET_OPTION, 4>([handle, option, 1, value]) }
}

/// Join or leave a multicast group.
pub fn net_group(handle: u64, op: u64, group: &NetGroup) -> i64 {
    // SAFETY: `group` is readable for the length given.
    unsafe {
        call::<SYS_NET_GROUP, 4>([
            handle,
            op,
            group as *const _ as u64,
            size_of::<NetGroup>() as u64,
        ])
    }
}

/// The addresses of the machine `name`, the best first and with port 0. How many there are, also
/// when `out` has no room for all.
pub fn net_resolve(name: &str, out: &mut [NetAddr]) -> i64 {
    // SAFETY: `name` is readable and `out` writable for the lengths given.
    unsafe {
        call::<SYS_NET_RESOLVE, 4>([
            name.as_ptr() as u64,
            name.len() as u64,
            out.as_mut_ptr() as u64,
            out.len() as u64,
        ])
    }
}
