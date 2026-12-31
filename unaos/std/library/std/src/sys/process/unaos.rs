//! UnaOS: starting another program (`SYS_SPAWN_PATH`), its pipe, its end.
//!
//! What the kernel gives a child is a program path and words. It starts with an empty environment
//! in the user's home folder. Its input is its own, empty unless its launcher writes to it: nothing
//! the parent could read reaches it. Its one output stream always goes to the console, and to its
//! launcher's pipe too: never to the parent's own output. A `Command` that asks for anything else
//! is refused before the child starts:
//! * the parent's input, which is what std gives a child by default: it would wait for ever;
//! * the parent's output, if that is a pipe and not the console;
//! * environment variables the child should see, or a folder other than the home;
//! * output thrown away, or output or input joined to a file.
//! * its stdout or its stderr alone: they are one stream, and
//!   `std::os::unaos::process::CommandExt::stderr_to_stdout` is how a caller asks for it as one.
use unaos_abi::*;

use super::env::{CommandEnv, CommandEnvs, CommandResolvedEnvs};
pub use crate::ffi::OsString as EnvKey;
use crate::ffi::{OsStr, OsString};
use crate::num::NonZero;
use crate::path::Path;
use crate::process::StdioPipes;
use crate::sync::Arc;
use crate::sys::fs::File;
use crate::sys::pal::path::{absolute, at_home};
use crate::sys::pal::{self, call, cvt, home, unsupported_err};
use crate::sys::pipe::{Link, Pipe};
use crate::{fmt, io};

/// Where a program named without a `/` is looked for: the system's program folder. (A `PATH`
/// variable cannot reach a child, and none exists at start.)
const PROGRAMS: &str = "/apps/";

/// How the child `pid` ended; `None` if it still runs (only without `block`). The one place that
/// asks the kernel.
///
/// A kernel without the call answers `-ENOSYS`, whose `ErrorKind` is `Unsupported`: never a status.
fn wait_child(pid: u64, block: bool) -> io::Result<Option<ExitStatus>> {
    let mut s = WaitStatus::default();
    let flags = if block { 0 } else { WAIT_NOHANG };
    // SAFETY: `s` is a writable WaitStatus.
    match unsafe { call(SYS_WAIT_PID, pid, (&raw mut s) as u64, flags, 0) } {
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

/// Whether the kernel can say how a child ended: `Unsupported` if not. Pid 0 is nobody's child.
fn can_wait() -> io::Result<()> {
    match wait_child(0, false) {
        Err(e) if e.kind() == io::ErrorKind::Unsupported => Err(e),
        _ => Ok(()),
    }
}

pub struct Command {
    program: OsString,
    args: Vec<OsString>,
    env: CommandEnv,
    cwd: Option<OsString>,
    stdin: Option<Stdio>,
    stdout: Option<Stdio>,
    stderr: Option<Stdio>,
    one_output: bool,
}

#[derive(Debug)]
pub enum Stdio {
    Inherit,
    Null,
    MakePipe,
    ParentStdout,
    ParentStderr,
    #[allow(dead_code)] // kept so that `Debug` shows it; a spawn refuses it
    InheritFile(File),
    #[allow(dead_code)]
    InheritPipe(ChildPipe),
}

fn refuse(what: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, what)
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
            one_output: false,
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

    pub fn stderr_to_stdout(&mut self) {
        self.one_output = true;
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

    fn program_path(&self) -> io::Result<String> {
        if self.program.as_encoded_bytes().contains(&b'/') {
            return Ok(absolute(Path::new(&self.program))?.path);
        }
        if self.program.is_empty() {
            return Err(pal::os_err(ENOENT));
        }
        let mut p = OsString::from(PROGRAMS);
        p.push(&self.program);
        Ok(absolute(Path::new(&p))?.path)
    }

    /// The environment and folder the child will really have must be the ones asked for.
    fn check_surroundings(&self) -> io::Result<()> {
        if !self.env.capture().is_empty() {
            return Err(refuse("UnaOS cannot give a child environment variables yet"));
        }
        let at_home = match &self.cwd {
            Some(d) => absolute(Path::new(d))?.path == home()?,
            None => at_home()?,
        };
        if !at_home {
            return Err(refuse("UnaOS can start a child only in the user's home folder yet"));
        }
        Ok(())
    }

    pub fn spawn(
        &mut self,
        default: Stdio,
        needs_stdin: bool,
    ) -> io::Result<(Process, StdioPipes)> {
        use Stdio::*;
        Link::pay_ends();
        self.check_surroundings()?;
        let null = Null;
        let stdin = self.stdin.as_ref().unwrap_or(if needs_stdin { &default } else { &null });
        let stdout = self.stdout.as_ref().unwrap_or(&default);
        // One stream: with `stderr_to_stdout`, stderr is wherever stdout is.
        let stderr = match self.one_output {
            true => stdout,
            false => self.stderr.as_ref().unwrap_or(&default),
        };
        match stdin {
            Null | MakePipe => {}
            Inherit => {
                return Err(refuse(
                    "UnaOS cannot share a program's input with a child yet: give the child \
                     Stdio::null() or Stdio::piped() as stdin",
                ));
            }
            _ => return Err(refuse("UnaOS cannot join a child's input to a file or a stream yet")),
        }
        for out in [stdout, stderr] {
            match out {
                MakePipe => {}
                Inherit | ParentStdout | ParentStderr if !pal::output_is_piped() => {}
                Inherit | ParentStdout | ParentStderr => {
                    return Err(refuse(
                        "this program's output is read by the program that started it, and UnaOS \
                         cannot give a child the same output yet",
                    ));
                }
                Null => return Err(refuse("UnaOS cannot throw a child's output away yet")),
                _ => {
                    return Err(refuse(
                        "UnaOS cannot join a child's output to a file or a pipe yet",
                    ));
                }
            }
        }
        if !self.one_output && (matches!(stdout, MakePipe) || matches!(stderr, MakePipe)) {
            return Err(refuse(
                "UnaOS cannot keep a child's stdout and stderr apart yet, so it cannot pipe one of \
                 them (std::os::unaos::process::CommandExt::stderr_to_stdout pipes both as one)",
            ));
        }
        let path = self.program_path()?;
        let words: Vec<SpawnArg> = self
            .args
            .iter()
            .map(|a| {
                let b = a.as_encoded_bytes();
                SpawnArg { ptr: b.as_ptr() as u64, len: b.len() as u64 }
            })
            .collect();
        // An empty word would come back as a bare "invalid argument".
        if words.iter().any(|w| w.len == 0) {
            return Err(refuse("UnaOS cannot pass an empty argument to a child yet"));
        }
        let argc = words.len() as u64;
        if argc > SPAWN_ARGC_MASK {
            return Err(pal::os_err(E2BIG));
        }
        // SAFETY: the path, the table and the words it points to are readable and outlive the call.
        let pid = cvt(unsafe {
            call(
                SYS_SPAWN_PATH,
                path.as_ptr() as u64,
                path.len() as u64,
                words.as_ptr() as u64,
                // Always a pipe: the child's input goes through it, and if only its end.
                argc | SPAWN_PIPE,
            )
        })?;
        let link = Link::new(pid);
        let mut process = Process { pid, link: Arc::clone(&link), ended: None };
        let mut pipes = StdioPipes { stdin: None, stdout: None, stderr: None };
        if matches!(stdout, MakePipe) {
            pipes.stdout = Some(link.reader());
        }
        if matches!(stdin, MakePipe) {
            pipes.stdin = Some(link.writer());
        } else if let Err(e) = link.end_input(2000) {
            let _ = process.kill();
            return Err(e);
        }
        Ok((process, pipes))
    }
}

/// Everything the child wrote, or an error. The kernel's pipe drops what a slow reader leaves, so
/// this reads without pause and `Pipe::read` fails if anything was dropped. A kernel that cannot
/// say how a child ended refuses here before the child is started, so nothing runs whose result
/// would be lost.
pub fn output(cmd: &mut Command) -> io::Result<(ExitStatus, Vec<u8>, Vec<u8>)> {
    can_wait()?;
    let (mut process, mut pipes) = cmd.spawn(Stdio::MakePipe, false)?;
    drop(pipes.stdin.take());
    let mut stdout = Vec::new();
    if let Some(out) = pipes.stdout.take() {
        out.read_to_end(&mut stdout)?;
    }
    // Only a command with `stderr_to_stdout` gets here with a pipe, and it has no other stream.
    Ok((process.wait()?, stdout, Vec::new()))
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
    link: Arc<Link>,
    ended: Option<ExitStatus>,
}

impl Process {
    pub fn id(&self) -> u32 {
        self.pid as u32
    }

    /// The kernel lets a parent stop a child it holds the pipe of, and every child here has one.
    pub fn kill(&mut self) -> io::Result<()> {
        if self.ended.is_some() {
            return Ok(());
        }
        // SAFETY: no pointers.
        match unsafe { call(SYS_KILL, self.pid, 0, 0, 0) } {
            ESRCH => Ok(()), // it has already ended
            r => cvt(r).map(drop),
        }
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        match self.ask(true)? {
            Some(s) => Ok(s),
            None => Err(unsupported_err()), /* `wait_child` does not answer "still running" to a
                                             * blocking ask */
        }
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.ask(false)
    }

    fn ask(&mut self, block: bool) -> io::Result<Option<ExitStatus>> {
        if self.ended.is_none() {
            // While a child may still be waiting for the end of its input, ask and tell in turn.
            while !Link::pay_ends() && self.ended.is_none() {
                self.ended = wait_child(self.pid, false)?;
                if !block {
                    break;
                }
                pal::sleep_ms(2);
            }
            if self.ended.is_none() {
                self.ended = wait_child(self.pid, block)?;
            }
            if self.ended.is_some() {
                self.link.give_back();
            }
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

/// The two are one stream in the kernel, so reading one after the other cannot block the child.
pub fn read_output(
    out: ChildPipe,
    stdout: &mut Vec<u8>,
    err: ChildPipe,
    stderr: &mut Vec<u8>,
) -> io::Result<()> {
    out.read_to_end(stdout)?;
    err.read_to_end(stderr)?;
    Ok(())
}

pub fn getpid() -> u32 {
    pal::info().pid as u32
}
