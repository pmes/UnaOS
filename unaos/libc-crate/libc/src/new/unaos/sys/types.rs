//! Header: `sys/types.h`

use crate::prelude::*;

pub type size_t = usize;
pub type ssize_t = isize;
pub type blkcnt_t = isize;
pub type blksize_t = isize;
pub type clockid_t = c_int;
pub type dev_t = u64;
pub type gid_t = u32;
pub type ino_t = usize;
pub type key_t = i32;
pub type mode_t = c_uint;
pub type nlink_t = usize;
pub type off_t = i64;
pub type pid_t = i32;
pub type suseconds_t = i64;
pub type useconds_t = u32;
pub type time_t = i64;
pub type uid_t = u32;

pub type pthread_key_t = c_uint;
pub type pthread_mutexattr_t = c_uint;

// The names that begin with two underscores are private to the C library, as is what is in them.
s! {
    pub struct pthread_t {
        __attrib: *mut c_void,
    }

    pub struct pthread_attr_t {
        __detachstate: c_int,
        __stack: *mut c_void,
        __stacksize: size_t,
        __guardsize: size_t,
    }

    pub struct pthread_cond_t {
        __waiter_queue: [*mut c_void; 2],
        __futex: u32,
        __is_shared: c_char,
        __is_realtime: c_char,
        __padding: [c_char; 2],
    }

    pub struct pthread_condattr_t {
        clock: clockid_t,
        pshared: c_int,
    }

    pub struct pthread_mutex_t {
        __ftxw: u32,
        // Five of one bit each: __priority_inherit, __recursive, __robust, __pshared, __error_checking.
        __flags: c_uint,
        __owner: pid_t,
        __lock_count: size_t,
    }

    pub struct pthread_once_t {
        __word: u32,
    }

    pub struct pthread_rwlock_t {
        // Two of one bit each: __is_pshared, __preference.
        __flags: c_uint,
        __state: c_int,
        __wait_queue_mutex: u32,
        __pending_readers: u32,
        __pending_writers: u32,
        __reader_serialization: u32,
        __writer_serialization: u32,
        __writer_tid: pid_t,
    }

    pub struct pthread_rwlockattr_t {
        pshared: c_int,
        pref: c_int,
    }
}

pub const PTHREAD_COND_INITIALIZER: pthread_cond_t = pthread_cond_t {
    __waiter_queue: [0 as *mut c_void; 2],
    __futex: 0,
    __is_shared: 0,
    __is_realtime: 1,
    __padding: [0; 2],
};
pub const PTHREAD_MUTEX_INITIALIZER: pthread_mutex_t = pthread_mutex_t {
    __ftxw: 0,
    __flags: 0,
    __owner: 0,
    __lock_count: 0,
};
pub const PTHREAD_ONCE_INIT: pthread_once_t = pthread_once_t { __word: 0 };
pub const PTHREAD_RWLOCK_INITIALIZER: pthread_rwlock_t = pthread_rwlock_t {
    __flags: 0,
    __state: 0,
    __wait_queue_mutex: 0,
    __pending_readers: 0,
    __pending_writers: 0,
    __reader_serialization: 0,
    __writer_serialization: 0,
    __writer_tid: 0,
};
