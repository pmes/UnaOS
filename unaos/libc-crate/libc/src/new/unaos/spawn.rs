//! Header: `spawn.h`

use crate::prelude::*;
use crate::{
    mode_t,
    pid_t,
};

s! {
    pub struct posix_spawn_file_actions_t {
        __front: *mut c_void,
        __back: *mut c_void,
    }

    /// Nothing is in it: the C library has no attributes to set.
    pub struct posix_spawnattr_t {
        __empty: [u8; 0],
    }
}

extern "C" {
    pub fn posix_spawn(
        pid: *mut pid_t,
        path: *const c_char,
        file_actions: *mut posix_spawn_file_actions_t,
        attrp: *mut posix_spawnattr_t,
        argv: *const *mut c_char,
        envp: *const *mut c_char,
    ) -> c_int;
    pub fn posix_spawn_file_actions_addclose(
        actions: *mut posix_spawn_file_actions_t,
        fd: c_int,
    ) -> c_int;
    pub fn posix_spawn_file_actions_adddup2(
        actions: *mut posix_spawn_file_actions_t,
        fd: c_int,
        newfd: c_int,
    ) -> c_int;
    pub fn posix_spawn_file_actions_addopen(
        actions: *mut posix_spawn_file_actions_t,
        fd: c_int,
        path: *const c_char,
        oflag: c_int,
        mode: mode_t,
    ) -> c_int;
    pub fn posix_spawn_file_actions_destroy(actions: *mut posix_spawn_file_actions_t) -> c_int;
    pub fn posix_spawn_file_actions_init(actions: *mut posix_spawn_file_actions_t) -> c_int;
}
