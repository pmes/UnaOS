// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! The files of the runs, on a host. Which worktrees there are is read from git's own common folder; no `git` is started.
//!
//! ONE door ([`Files::open`]) for a record and for a log: no link is followed, nothing that is not a regular file is read (a pipe cannot
//! hold the view up), and the OPEN file is held against its place: directly in the run's folder, directly in that worktree's runs. One name
//! may be a link, `output.<device>-<inode>.log`, the file a person sent a build's output to: what is opened must be the very file the
//! name says, and belong to the owner of the run's folder.

use aule_core::host::{Alive, Host, Now, Process, Refused, Stat, Tree};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// Two of `open`'s flags and one error, as the machines this is built for number them (std names none of them).
#[cfg(target_os = "macos")]
mod sys {
    pub const O_NONBLOCK: i32 = 0x4;
    pub const O_NOFOLLOW: i32 = 0x100;
    pub const ELOOP: i32 = 62;
}
#[cfg(target_os = "linux")]
mod sys {
    pub const O_NONBLOCK: i32 = 0o4000;
    pub const O_NOFOLLOW: i32 = if cfg!(any(target_arch = "aarch64", target_arch = "arm")) { 0o100000 } else { 0o400000 };
    pub const ELOOP: i32 = 40;
}

const TREES: usize = 4096;
const NAMES: usize = 1000;

pub struct Files {
    start: PathBuf,
    /// The runs folders seen so far, resolved. A tree's key is its place here.
    runs: Vec<PathBuf>,
    boot: String,
    space: String,
    offset: i32,
}

/// The first line of a small file.
fn small(path: &Path) -> Option<String> {
    let mut s = String::new();
    File::open(path).ok()?.take(4096).read_to_string(&mut s).ok()?;
    Some(s.lines().next()?.trim().to_string())
}

/// git's common folder for the worktree `root`.
fn common(root: &Path) -> Option<PathBuf> {
    let dot = root.join(".git");
    if dot.is_dir() {
        return dot.canonicalize().ok();
    }
    let own = root.join(small(&dot)?.strip_prefix("gitdir:")?.trim());
    let common = own.join(small(&own.join("commondir"))?);
    common.canonicalize().ok()
}

/// Every worktree: the main one, then the others.
fn worktrees(start: &Path) -> Vec<PathBuf> {
    let Some((root, git)) = start.ancestors().find_map(|a| Some((a, common(a)?))) else { return Vec::new() };
    let mut out = vec![root.to_path_buf()];
    out.extend(git.parent().filter(|_| git.ends_with(".git")).map(Path::to_path_buf));
    let others = fs::read_dir(git.join("worktrees")).into_iter().flatten().take(TREES).flatten();
    out.extend(others.filter_map(|e| Some(Path::new(&small(&e.path().join("gitdir"))?).parent()?.to_path_buf())));
    out
}

fn why(e: &std::io::Error) -> Refused {
    match e.kind() {
        ErrorKind::NotFound => Refused::Gone,
        ErrorKind::PermissionDenied => Refused::Denied,
        _ if e.raw_os_error() == Some(sys::ELOOP) => Refused::Outside,
        _ => Refused::Failed,
    }
}

/// Device and inode number in `output.<device>-<inode>.log`.
fn named(file: &str) -> Option<(u64, u64)> {
    let (dev, ino) = file.strip_prefix("output.")?.strip_suffix(".log")?.split_once('-')?;
    Some((dev.parse().ok()?, ino.parse().ok()?))
}

/// "+0130" in seconds.
fn offset(s: &str) -> Option<i32> {
    let n: i32 = s.trim().parse().ok()?;
    (-2400..=2400).contains(&n).then(|| (n / 100 * 60 + n % 100) * 60)
}

impl Files {
    pub fn new(start: &Path) -> Files {
        let zone = Command::new("date").arg("+%z").output().ok();
        Files {
            start: start.canonicalize().unwrap_or_else(|_| start.to_path_buf()),
            runs: Vec::new(),
            boot: small(Path::new("/proc/sys/kernel/random/boot_id")).unwrap_or_default(),
            space: fs::read_link("/proc/self/ns/pid").map(|p| p.to_string_lossy().chars().filter(char::is_ascii_digit).collect()).unwrap_or_default(),
            offset: zone.and_then(|o| offset(&String::from_utf8_lossy(&o.stdout))).unwrap_or(0),
        }
    }

    fn open(&self, tree: u32, run: &str, file: &str) -> Result<(File, fs::Metadata), Refused> {
        let runs = self.runs.get(tree as usize).ok_or(Refused::Gone)?;
        let plain = |s: &str| !s.is_empty() && !s.starts_with('.') && !s.contains('/');
        if !plain(run) || !plain(file) {
            return Err(Refused::Outside);
        }
        let folder = runs.join(run);
        if !fs::symlink_metadata(&folder).map_err(|e| why(&e))?.is_dir() {
            return Err(Refused::Outside);
        }
        let path = folder.join(file);
        if let Some(id) = named(file).filter(|_| fs::symlink_metadata(&path).is_ok_and(|m| m.is_symlink())) {
            let open = OpenOptions::new().read(true).custom_flags(sys::O_NONBLOCK).open(&path).map_err(|e| why(&e))?;
            let meta = open.metadata().map_err(|e| why(&e))?;
            if !meta.is_file() {
                return Err(Refused::NotAFile);
            }
            if (meta.dev(), meta.ino()) != id {
                return Err(Refused::Gone); // another file is in its place now
            }
            let owner = fs::symlink_metadata(&folder).map_err(|e| why(&e))?.uid();
            return if meta.uid() == owner { Ok((open, meta)) } else { Err(Refused::Outside) };
        }
        let open = OpenOptions::new().read(true).custom_flags(sys::O_NOFOLLOW | sys::O_NONBLOCK).open(&path).map_err(|e| why(&e))?;
        let meta = open.metadata().map_err(|e| why(&e))?;
        if !meta.is_file() {
            return Err(Refused::NotAFile);
        }
        // The folder may have been changed for a link since it was looked at: where is what was opened?
        let place = path.canonicalize().map_err(|e| why(&e))?;
        let there = fs::symlink_metadata(&place).map_err(|e| why(&e))?;
        if place != path || (there.dev(), there.ino()) != (meta.dev(), meta.ino()) {
            return Err(Refused::Outside);
        }
        Ok((open, meta))
    }
}

impl Host for Files {
    fn trees(&mut self) -> Vec<Tree> {
        let mut out: Vec<Tree> = Vec::new();
        for root in worktrees(&self.start) {
            let Ok(runs) = root.join("unaos/target/runs").canonicalize() else { continue };
            if !runs.is_dir() {
                continue;
            }
            let at = self.runs.iter().position(|r| *r == runs).unwrap_or_else(|| {
                self.runs.push(runs);
                self.runs.len() - 1
            });
            let Ok(key) = u32::try_from(at) else { continue };
            if out.iter().all(|t| t.key != key) {
                out.push(Tree { key, name: root.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()) });
            }
        }
        out
    }

    fn runs(&mut self, tree: u32) -> Vec<String> {
        let Some(dir) = self.runs.get(tree as usize) else { return Vec::new() };
        fs::read_dir(dir).into_iter().flatten().take(NAMES).flatten().filter_map(|e| e.file_name().into_string().ok()).collect()
    }

    fn stat(&mut self, tree: u32, run: &str, file: &str) -> Result<Stat, Refused> {
        let (_, m) = self.open(tree, run, file)?;
        Ok(Stat { len: m.len(), written: u64::try_from(m.mtime()).unwrap_or(0), id: m.ino() ^ m.dev().rotate_left(48) })
    }

    fn read(&mut self, tree: u32, run: &str, file: &str, at: u64, buf: &mut [u8]) -> Result<usize, Refused> {
        let (mut f, _) = self.open(tree, run, file)?;
        f.seek(SeekFrom::Start(at)).map_err(|e| why(&e))?;
        f.read(buf).map_err(|e| why(&e))
    }

    fn place(&mut self, tree: u32, run: &str, file: &str) -> Result<String, Refused> {
        self.open(tree, run, file)?;
        let own = self.runs.get(tree as usize).ok_or(Refused::Gone)?.join(run).join(file);
        // The caller's own file by its own name; by the link in the run's folder when that name cannot be shown.
        let there = own.canonicalize().map_err(|e| why(&e))?;
        let there = there.to_str().filter(|p| aule_core::clean::pasted(p).is_some());
        Ok(there.map_or_else(|| own.to_string_lossy().into_owned(), str::to_string))
    }

    fn alive(&mut self, p: &Process) -> Alive {
        if p.boot.is_empty() || p.pid == 0 || self.boot.is_empty() {
            return Alive::Unknown;
        }
        if p.boot != self.boot {
            return Alive::No; // the machine was started again since
        }
        if p.space != self.space {
            return Alive::Unknown; // a pid of another namespace says nothing here
        }
        match fs::read(format!("/proc/{}/stat", p.pid)) {
            Err(e) if e.kind() == ErrorKind::NotFound => Alive::No,
            Err(_) => Alive::Unknown,
            Ok(b) => {
                // `pid (name) state …`: the name may hold anything, so from its last `)`. The start time is the 22nd field.
                let s = String::from_utf8_lossy(&b).into_owned();
                let rest: Vec<&str> = s.rsplit(')').next().unwrap_or("").split_whitespace().collect();
                match (rest.first(), rest.get(19)) {
                    (Some(&"Z" | &"X"), _) => Alive::No,
                    (_, Some(&t)) if t == p.started => Alive::Yes,
                    (_, Some(_)) => Alive::No, // the number was given to another process
                    _ => Alive::Unknown,
                }
            }
        }
    }

    fn now(&mut self) -> Now {
        let up = small(Path::new("/proc/uptime")).and_then(|s| {
            let (a, b) = s.split(' ').next()?.split_once('.')?;
            a.parse::<u64>().ok()?.checked_mul(100)?.checked_add(b.parse().ok()?)
        });
        let wall = SystemTime::now().duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs());
        Now { wall, up, boot: self.boot.clone(), offset: self.offset }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// A folder of this test's own under the build's folder, taken away after it.
    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Dir {
            let base = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
            let d = base.join(format!("aule-watch-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(&d).unwrap();
            Dir(d.canonicalize().unwrap())
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const RUN: &str = "20261229T140211Z-7";

    #[test]
    fn every_worktree_is_found_from_any_of_them() {
        let d = Dir::new("trees");
        let (main, side) = (d.0.join("main"), d.0.join("side"));
        fs::create_dir_all(main.join(".git/worktrees/side")).unwrap();
        fs::write(main.join(".git/worktrees/side/gitdir"), format!("{}\n", side.join(".git").display())).unwrap();
        fs::write(main.join(".git/worktrees/side/commondir"), "../..\n").unwrap();
        for t in [&main, &side] {
            fs::create_dir_all(t.join("unaos/target/runs").join(RUN)).unwrap();
        }
        fs::write(side.join(".git"), format!("gitdir: {}\n", main.join(".git/worktrees/side").display())).unwrap();
        for start in [main.join("unaos"), side.join("unaos")] {
            let mut f = Files::new(&start);
            let mut names: Vec<String> = f.trees().into_iter().map(|t| t.name).collect();
            names.sort();
            assert_eq!(names, ["main", "side"]);
            assert_eq!(f.runs(0), [RUN]);
        }

    }

    #[test]
    fn only_a_plain_file_in_the_runs_own_folder_is_opened() {
        let d = Dir::new("door");
        let runs = d.0.join("runs");
        let run = runs.join(RUN);
        fs::create_dir_all(&run).unwrap();
        fs::write(d.0.join("secret"), "s").unwrap();
        fs::write(run.join("a.log"), "hello").unwrap();
        fs::create_dir(run.join("folder")).unwrap();
        symlink(d.0.join("secret"), run.join("link.log")).unwrap();
        assert!(Command::new("mkfifo").arg(run.join("pipe.log")).status().unwrap().success());
        symlink(&run, runs.join("20261229T140211Z-8")).unwrap();
        let mut f = Files::new(&d.0);
        f.runs.push(runs);
        assert_eq!(f.stat(0, RUN, "a.log").unwrap().len, 5);
        let mut buf = [0; 9];
        assert_eq!(f.read(0, RUN, "a.log", 1, &mut buf), Ok(4));
        assert_eq!(f.read(0, RUN, "a.log", 99, &mut buf), Ok(0));
        assert_eq!(f.stat(0, RUN, "link.log"), Err(Refused::Outside));
        assert_eq!(f.stat(0, RUN, "pipe.log"), Err(Refused::NotAFile));
        assert_eq!(f.stat(0, RUN, "folder"), Err(Refused::NotAFile));
        assert_eq!(f.stat(0, RUN, "none.log"), Err(Refused::Gone));
        assert_eq!(f.stat(0, "20261229T140211Z-8", "a.log"), Err(Refused::Outside));
        // The caller's own file, by a link that names it.
        let m = fs::metadata(d.0.join("secret")).unwrap();
        let link = format!("output.{}-{}.log", m.dev(), m.ino());
        symlink(d.0.join("secret"), run.join(&link)).unwrap();
        assert_eq!(f.stat(0, RUN, &link).unwrap().len, 1);
        assert_eq!(f.place(0, RUN, &link).unwrap(), d.0.join("secret").to_str().unwrap()); // its own name
        assert_eq!(f.place(0, RUN, "a.log").unwrap(), run.join("a.log").to_str().unwrap());
        assert_eq!((f.place(0, RUN, "link.log"), f.place(0, RUN, "none.log")), (Err(Refused::Outside), Err(Refused::Gone)));
        fs::rename(d.0.join("secret"), d.0.join("se\u{1b}[2Jcret")).unwrap();
        fs::remove_file(run.join(&link)).unwrap();
        symlink(d.0.join("se\u{1b}[2Jcret"), run.join(&link)).unwrap();
        assert_eq!(f.place(0, RUN, &link).unwrap(), run.join(&link).to_str().unwrap()); // a name that cannot be shown
        let other = format!("output.{}-{}.log", m.dev(), m.ino() + 1);
        symlink(d.0.join("secret"), run.join(&other)).unwrap();
        assert_eq!(f.stat(0, RUN, &other), Err(Refused::Gone));
        for bad in ["../../secret", "..", "", "/etc/passwd"] {
            assert_eq!(f.stat(0, RUN, bad), Err(Refused::Outside), "{bad}");
            assert_eq!(f.stat(0, bad, "a.log"), Err(Refused::Outside), "{bad}");
        }
    }

    #[test]
    fn a_pid_alone_does_not_say_it_is_the_same_process() {
        let mut f = Files::new(Path::new("."));
        if f.boot.is_empty() {
            return println!("NOT RUN aule-watch::a_pid_alone_does_not_say_it_is_the_same_process: no /proc here");
        }
        let s = fs::read_to_string("/proc/self/stat").unwrap();
        let started = s.rsplit(')').next().unwrap().split_whitespace().nth(19).unwrap().to_string();
        let me = Process { pid: std::process::id(), boot: f.boot.clone(), space: f.space.clone(), started };
        assert_eq!(f.alive(&me), Alive::Yes);
        assert_eq!(f.alive(&Process { started: "1".into(), ..me.clone() }), Alive::No);
        assert_eq!(f.alive(&Process { boot: "another".into(), ..me.clone() }), Alive::No);
        assert_eq!(f.alive(&Process { space: "1".into(), ..me.clone() }), Alive::Unknown);
        assert_eq!(f.alive(&Process { boot: String::new(), ..me }), Alive::Unknown);
    }

    #[test]
    fn a_zone_is_read() {
        assert_eq!((offset("+0130\n"), offset("-0330"), offset("x")), (Some(5400), Some(-12600), None));
        assert_eq!(offset("2147483647"), None);
    }
}
