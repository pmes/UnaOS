//! UnaOS: starting another program, and how it ended.
use unaos_abi::{self as abi, *};

use super::env::{CommandEnv, CommandEnvs, CommandResolvedEnvs};
use crate::collections::BTreeMap;
pub use crate::ffi::OsString as EnvKey;
use crate::ffi::{OsStr, OsString};
use crate::num::NonZero;
use crate::os::unaos::io::{AsHandle, AsRawHandle, OwnedHandle, RawHandle};
use crate::path::Path;
use crate::process::StdioPipes;
use crate::sys::fs::File;
use crate::sys::pal::path::{absolute, cwd};
use crate::sys::pal::{self, cvt, unsupported_err};
use crate::sys::pipe::{Pipe, pipe};
use crate::{fmt, io};

/// Where a program named without a `/` is looked for if the child gets no `PATH`: the system's
/// program folder.
const PROGRAMS: &str = "/apps";

/// How the child `pid` ended; `None` if it still runs (only without `block`).
fn wait_child(pid: u64, block: bool) -> io::Result<Option<ExitStatus>> {
    let mut s = WaitStatus::default();
    let flags = if block { 0 } else { WAIT_NOHANG };
    match abi::wait_pid(pid, &mut s, flags) {
        EAGAIN if !block => return Ok(None),
        0 => {}
        r if r < 0 => return Err(pal::os_err(r)),
        _ => return Err(ODD_ANSWER),
    }
    match s.kind {
        WAIT_EXITED => Ok(Some(ExitStatus::Exited(s.code))),
        WAIT_KILLED => Ok(Some(ExitStatus::Killed)),
        WAIT_FAULTED => Ok(Some(ExitStatus::Faulted)),
        _ => Err(ODD_ANSWER),
    }
}

const ODD_ANSWER: io::Error = io::const_error!(
    io::ErrorKind::InvalidData,
    "the kernel's answer about the child was not understood",
);

pub struct Command {
    program: OsString,
    args: Vec<OsString>,
    env: CommandEnv,
    cwd: Option<OsString>,
    stdin: Option<Stdio>,
    stdout: Option<Stdio>,
    stderr: Option<Stdio>,
    /// What the child gets beside its streams, by the child's numbers.
    handles: BTreeMap<RawHandle, OwnedHandle>,
}

#[derive(Debug)]
pub enum Stdio {
    Inherit,
    Null,
    MakePipe,
    ParentStdout,
    ParentStderr,
    InheritFile(File),
    InheritPipe(ChildPipe),
}

impl Command {
    pub fn new(program: &OsStr) -> Command {
        Command {
            program: program.to_owned(),
            args: vec![program.to_owned()],
            env: Default::default(),
            cwd: None,
            stdin: None,
            stdout: None,
            stderr: None,
            handles: BTreeMap::new(),
        }
    }

    pub fn arg(&mut self, arg: &OsStr) {
        self.args.push(arg.to_owned());
    }

    pub fn env_mut(&mut self) -> &mut CommandEnv {
        &mut self.env
    }

    pub fn cwd(&mut self, dir: &OsStr) {
        self.cwd = Some(dir.to_owned());
    }

    pub fn stdin(&mut self, stdin: Stdio) {
        self.stdin = Some(stdin);
    }

    pub fn stdout(&mut self, stdout: Stdio) {
        self.stdout = Some(stdout);
    }

    pub fn stderr(&mut self, stderr: Stdio) {
        self.stderr = Some(stderr);
    }

    pub fn handle(&mut self, child: RawHandle, handle: OwnedHandle) {
        self.handles.insert(child, handle);
    }

    pub fn get_program(&self) -> &OsStr {
        &self.program
    }

    pub fn get_args(&self) -> CommandArgs<'_> {
        let mut iter = self.args.iter();
        iter.next();
        CommandArgs { iter }
    }

    pub fn get_envs(&self) -> CommandEnvs<'_> {
        self.env.iter()
    }

    pub fn get_env_clear(&self) -> bool {
        self.env.does_clear()
    }

    pub fn get_resolved_envs(&self) -> CommandResolvedEnvs {
        CommandResolvedEnvs::new(self.env.capture())
    }

    pub fn get_current_dir(&self) -> Option<&Path> {
        self.cwd.as_ref().map(|cs| Path::new(cs))
    }

    fn program_path(&self, env: &BTreeMap<OsString, OsString>) -> io::Result<String> {
        if self.program.as_encoded_bytes().contains(&b'/') {
            return Ok(absolute(Path::new(&self.program))?.path);
        }
        if self.program.is_empty() {
            return Err(pal::os_err(ENOENT));
        }
        let folders = env.get(OsStr::new("PATH")).map_or(OsStr::new(PROGRAMS), |p| &**p);
        // As the shell does, which finds a program by its name without the `.ELF` of its file.
        let mut with_suffix = self.program.clone();
        with_suffix.push(crate::env::consts::EXE_SUFFIX);
        crate::env::split_paths(folders)
            .flat_map(|f| [f.join(&self.program), f.join(&with_suffix)])
            .filter_map(|p| absolute(&p).ok())
            .find(|p| crate::fs::metadata(&p.path).is_ok_and(|m| m.is_file()))
            .map(|p| p.path)
            .ok_or_else(|| pal::os_err(ENOENT))
    }

    pub fn spawn(
        &mut self,
        default: Stdio,
        needs_stdin: bool,
    ) -> io::Result<(Process, StdioPipes)> {
        let env = self.env.capture();
        let path = self.program_path(&env)?;
        // Without a login there may be no folder at all, which is no reason not to start.
        let cwd = match &self.cwd {
            Some(d) => absolute(Path::new(d))?.path,
            None => cwd().unwrap_or_default(),
        };
        let vars: Vec<OsString> = env
            .into_iter()
            .map(|(mut var, value)| {
                var.push("=");
                var.push(value);
                var
            })
            .collect();
        let args = spawn_args(&self.args)?;
        let vars = spawn_args(&vars)?;
        if args.iter().chain(&vars).map(|a| a.len as usize + 1).sum::<usize>() > SPAWN_WORDS_MAX {
            return Err(pal::os_err(E2BIG));
        }

        let default_in = if needs_stdin { &default } else { &Stdio::Null };
        let stdin = self.stdin.as_ref().unwrap_or(default_in).open(0)?;
        let stdout = self.stdout.as_ref().unwrap_or(&default).open(1)?;
        let stderr = self.stderr.as_ref().unwrap_or(&default).open(2)?;
        let extra: Vec<SpawnHandle> = self
            .handles
            .iter()
            .map(|(&child, h)| SpawnHandle { child, handle: h.as_raw_handle() })
            .collect();
        // SAFETY: all of it is readable and outlives the call. The child's ends of the pipes close
        // here when this function returns: the child has its own by then.
        let pid = cvt(unsafe {
            abi::spawn(&SpawnReq {
                path: spawn_arg(path.as_bytes()),
                args: args.as_ptr().expose_provenance() as u64,
                args_len: args.len() as u64,
                env: vars.as_ptr().expose_provenance() as u64,
                env_len: vars.len() as u64,
                cwd: spawn_arg(cwd.as_bytes()),
                stdio: [stdin.child, stdout.child, stderr.child],
                extra: extra.as_ptr().expose_provenance() as u64,
                extra_len: extra.len() as u64,
            })
        })?;
        let pipes = StdioPipes { stdin: stdin.ours, stdout: stdout.ours, stderr: stderr.ours };
        Ok((Process { pid, ended: None }, pipes))
    }
}

fn spawn_arg(b: &[u8]) -> SpawnArg {
    SpawnArg { ptr: b.as_ptr().expose_provenance() as u64, len: b.len() as u64 }
}

fn spawn_args(all: &[OsString]) -> io::Result<Vec<SpawnArg>> {
    if all.iter().any(|a| a.as_encoded_bytes().contains(&0)) {
        return Err(io::const_error!(
            io::ErrorKind::InvalidInput,
            "nul byte found in provided data",
        ));
    }
    Ok(all.iter().map(|a| spawn_arg(a.as_encoded_bytes())).collect())
}

/// One of a child's three streams.
struct Stream {
    /// This program's handle that the child gets a duplicate of.
    child: u64,
    /// The end of a new pipe that `child` is.
    _theirs: Option<Pipe>,
    /// The end that stays here.
    ours: Option<Pipe>,
}

impl Stdio {
    fn open(&self, stream: u64) -> io::Result<Stream> {
        let child = match self {
            Stdio::Inherit => stream,
            Stdio::Null => HANDLE_NULL,
            Stdio::MakePipe => {
                let (reader, writer) = pipe()?;
                let (theirs, ours) = if stream == 0 { (reader, writer) } else { (writer, reader) };
                let child = theirs.raw();
                return Ok(Stream { child, _theirs: Some(theirs), ours: Some(ours) });
            }
            Stdio::ParentStdout => 1,
            Stdio::ParentStderr => 2,
            Stdio::InheritFile(f) => f.as_handle().as_raw_handle(),
            Stdio::InheritPipe(p) => p.raw(),
        };
        Ok(Stream { child, _theirs: None, ours: None })
    }
}

impl From<ChildPipe> for Stdio {
    fn from(pipe: ChildPipe) -> Stdio {
        Stdio::InheritPipe(pipe)
    }
}

impl From<io::Stdout> for Stdio {
    fn from(_: io::Stdout) -> Stdio {
        Stdio::ParentStdout
    }
}

impl From<io::Stderr> for Stdio {
    fn from(_: io::Stderr) -> Stdio {
        Stdio::ParentStderr
    }
}

impl From<File> for Stdio {
    fn from(file: File) -> Stdio {
        Stdio::InheritFile(file)
    }
}

impl fmt::Debug for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if f.alternate() {
            return f
                .debug_struct("Command")
                .field("program", &self.program)
                .field("args", &self.args)
                .field("env", &self.env)
                .field("cwd", &self.cwd)
                .field("stdin", &self.stdin)
                .field("stdout", &self.stdout)
                .field("stderr", &self.stderr)
                .field("handles", &self.handles)
                .finish();
        }
        write!(f, "{:?}", self.program)?;
        for arg in &self.args[1..] {
            write!(f, " {arg:?}")?;
        }
        Ok(())
    }
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub enum ExitStatus {
    /// What the child gave `SYS_EXIT`, whole.
    Exited(u64),
    Killed,
    Faulted,
}

impl Default for ExitStatus {
    fn default() -> Self {
        ExitStatus::Exited(0)
    }
}

impl ExitStatus {
    pub fn exit_ok(&self) -> Result<(), ExitStatusError> {
        if *self == ExitStatus::Exited(0) { Ok(()) } else { Err(ExitStatusError(*self)) }
    }

    pub fn code(&self) -> Option<i32> {
        match *self {
            // An i32 as this std gives it to the kernel, or as a program may that extends the sign.
            // A larger value has no std exit code; it is not cut down to one that says success.
            ExitStatus::Exited(c) => {
                u32::try_from(c).map(|c| c as i32).or_else(|_| i32::try_from(c as i64)).ok()
            }
            _ => None,
        }
    }
}

impl fmt::Display for ExitStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExitStatus::Exited(c) => match self.code() {
                Some(code) => write!(f, "exit code: {code}"),
                None => write!(f, "exit code: {c:#x}"),
            },
            ExitStatus::Killed => f.write_str("it was stopped"),
            ExitStatus::Faulted => f.write_str("it was ended by a fault"),
        }
    }
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub struct ExitStatusError(ExitStatus);

impl Into<ExitStatus> for ExitStatusError {
    fn into(self) -> ExitStatus {
        self.0
    }
}

impl ExitStatusError {
    pub fn code(self) -> Option<NonZero<i32>> {
        self.0.code().and_then(NonZero::new)
    }
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub struct ExitCode(u8);

impl ExitCode {
    pub const SUCCESS: ExitCode = ExitCode(0);
    pub const FAILURE: ExitCode = ExitCode(1);

    pub fn as_i32(&self) -> i32 {
        self.0 as i32
    }
}

impl From<u8> for ExitCode {
    fn from(code: u8) -> Self {
        Self(code)
    }
}

pub struct Process {
    pid: u64,
    ended: Option<ExitStatus>,
}

impl Process {
    pub fn id(&self) -> u32 {
        self.pid as u32
    }

    pub fn kill(&mut self) -> io::Result<()> {
        if self.ended.is_some() {
            return Ok(());
        }
        match abi::kill(self.pid) {
            ESRCH => Ok(()), // it has already ended
            r => cvt(r).map(drop),
        }
    }

    pub fn stop(&self) -> io::Result<()> {
        if self.ended.is_some() {
            return Ok(());
        }
        match abi::stop(self.pid) {
            ESRCH => Ok(()), // it has already ended
            r => cvt(r).map(drop),
        }
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        // The kernel does not answer "still running" to a wait that waits.
        self.ask(true)?.ok_or_else(unsupported_err)
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.ask(false)
    }

    fn ask(&mut self, block: bool) -> io::Result<Option<ExitStatus>> {
        if self.ended.is_none() {
            self.ended = wait_child(self.pid, block)?;
        }
        Ok(self.ended)
    }
}

pub struct CommandArgs<'a> {
    iter: crate::slice::Iter<'a, OsString>,
}

impl<'a> Iterator for CommandArgs<'a> {
    type Item = &'a OsStr;
    fn next(&mut self) -> Option<&'a OsStr> {
        self.iter.next().map(|os| &**os)
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.iter.size_hint()
    }
}

impl<'a> ExactSizeIterator for CommandArgs<'a> {}

impl<'a> fmt::Debug for CommandArgs<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter.clone()).finish()
    }
}

pub type ChildPipe = Pipe;

/// Reads whichever has something, so that a child that fills one pipe while the other is read is
/// not left waiting.
pub fn read_output(
    out: ChildPipe,
    stdout: &mut Vec<u8>,
    err: ChildPipe,
    stderr: &mut Vec<u8>,
) -> io::Result<()> {
    let item = |p: &ChildPipe| PollItem { handle: p.raw(), want: POLL_READ, ready: 0 };
    let mut items = [item(&out), item(&err)];
    let mut part = vec![0; 16 * 1024];
    loop {
        cvt(abi::poll(&mut items, FUTEX_FOREVER))?;
        if items[0].ready != 0 {
            match out.read(&mut part)? {
                0 => return err.read_to_end(stderr).map(drop),
                n => stdout.extend_from_slice(&part[..n]),
            }
        }
        if items[1].ready != 0 {
            match err.read(&mut part)? {
                0 => return out.read_to_end(stdout).map(drop),
                n => stderr.extend_from_slice(&part[..n]),
            }
        }
    }
}

pub fn getpid() -> u32 {
    pal::pid() as u32
}
