// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// SELFSRC (LEDGER SR2162): SRC.TGZ against `git archive`, and packed again from its own unpacked tree.
use super::*;
use std::process::Command;

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("src-along-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn git(dir: &Path, args: &[&str]) -> Vec<u8> {
    let o = Command::new("git")
        .args(args)
        .current_dir(dir)
        .envs([("GIT_CONFIG_NOSYSTEM", "1"), ("HOME", "/nonexistent"), ("TZ", "UTC")])
        .envs([("GIT_AUTHOR_NAME", "a"), ("GIT_AUTHOR_EMAIL", "a@b"), ("GIT_COMMITTER_NAME", "a"), ("GIT_COMMITTER_EMAIL", "a@b")])
        .envs([("GIT_AUTHOR_DATE", "1700000000 +0130"), ("GIT_COMMITTER_DATE", "1700000100 -0500")])
        .output()
        .expect("git");
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    o.stdout
}

fn put(root: &Path, path: &str, data: &[u8]) {
    let f = root.join(path);
    fs::create_dir_all(f.parent().unwrap()).unwrap();
    fs::write(f, data).unwrap();
}

/// A checkout with a commit, then things git archive leaves out: build output and an untracked file.
fn checkout(tag: &str) -> PathBuf {
    let d = scratch(tag).join("repo");
    fs::create_dir_all(&d).unwrap();
    git(&d, &["init", "-q", "-b", "main"]);
    put(&d, ".gitignore", b"target/\n*.img\n!keep.img\n");
    put(&d, "sub/.gitignore", b"/local\n");
    put(&d, "keep.img", b"tracked");
    put(&d, "a.txt", b"one\n");
    put(&d, "a/b/c.rs", b"fn main() {}\n");
    put(&d, "empty", b"");
    put(&d, "tools/run.sh", b"#!/bin/sh\necho\n");
    put(&d, "docs/dev/evidence/round/log.txt", b"twelve bytes");
    put(&d, "docs/dev/evidence/shot.png", b"four");
    put(&d, "docs/dev/evidence.md", b"beside the folder: packed\n");
    put(&d, "sub/docs/dev/evidence/x", b"another folder of that name: packed\n");
    put(&d, &format!("{}/{}", "deep".repeat(20), "n".repeat(120)), b"needs a pax record");
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        fs::set_permissions(d.join("tools/run.sh"), PermissionsExt::from_mode(0o755)).unwrap();
        symlink("../a.txt", d.join("tools/link")).unwrap();
    }
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-qm", "source"]);
    put(&d, "target/debug/out", b"build output");
    put(&d, "notes.txt", b"untracked");
    d
}

/// Unpack as the machine does: every mode the same, links left out if `plain`.
fn unpack(tgz: &Path, to: &Path, plain: bool) {
    let tar = tar_core::gunzip(&fs::read(tgz).unwrap(), ROOM).unwrap();
    for m in tar_core::read(&tar).unwrap().members {
        match m.kind {
            tar_core::Kind::Folder => fs::create_dir_all(to.join(&m.path)).unwrap(),
            tar_core::Kind::File => put(to, &m.path, m.data),
            #[cfg(unix)]
            tar_core::Kind::Link if !plain => std::os::unix::fs::symlink(&m.target, to.join(&m.path)).unwrap(),
            tar_core::Kind::Link => {}
        }
        #[cfg(unix)]
        if m.kind == tar_core::Kind::File {
            use std::os::unix::fs::PermissionsExt;
            let mode = if plain { 0o755 } else if m.executable { 0o775 } else { 0o664 };
            fs::set_permissions(to.join(&m.path), PermissionsExt::from_mode(mode)).unwrap();
        }
    }
}

/// Pack `root`; the archive, and the lines of SRC.SHA without the branch.
fn packed(root: &Path, tag: &str) -> (PathBuf, Vec<u8>, Vec<String>) {
    let out = root.parent().unwrap().join(tag);
    fs::create_dir_all(&out).unwrap();
    pack(root, &out, ROOM).unwrap();
    let sha = fs::read_to_string(out.join("SRC.SHA")).unwrap();
    let tgz = out.join("SRC.TGZ");
    (tgz.clone(), fs::read(tgz).unwrap(), sha.lines().filter(|l| !l.starts_with("branch")).map(String::from).collect())
}

fn is_git_archive_and_the_manifest(root: &Path) -> usize {
    let s = Source::open(root).unwrap();
    let ours = s.tar(ROOM).unwrap();
    // git's own word for the same thing: the commit less the prefix, its comment and its folders as git writes them.
    let without: Vec<String> = LEFT_OUT.iter().map(|p| format!(":(exclude){}", p.trim_end_matches('/'))).collect();
    let mut args = vec!["archive", "--format=tar", "HEAD", "--", "."];
    args.extend(without.iter().map(String::as_str));
    let theirs = git(root, &args);
    let end = theirs.iter().rposition(|&b| b != 0).unwrap().next_multiple_of(512);
    assert!(ours[..end] == theirs[..end], "differs from git archive at byte {:?}", ours.iter().zip(&theirs[..end]).position(|(a, b)| a != b));
    let rest = tar_core::read(&ours[end..]).unwrap().members;
    assert_eq!(rest.iter().map(|m| m.path.as_str()).collect::<Vec<_>>(), [MANIFEST]);
    s.check(&ours).unwrap();
    s.files.len()
}

#[test]
fn a_checkout_packs_as_git_archive_does() {
    let d = checkout("git");
    is_git_archive_and_the_manifest(&d);
    let s = Source::open(&d).unwrap();
    assert_eq!(s.left, [Left { prefix: "docs/dev/evidence/".into(), files: 2, bytes: 16 }]);
    assert!(s.files.contains_key("docs/dev/evidence.md") && s.files.contains_key("sub/docs/dev/evidence/x"), "only the prefix");
    assert!(s.manifest().contains("\nedited no\nleft-out 2 16 docs/dev/evidence/\nfiles 11\n"), "{}", s.manifest());
    assert_eq!(Source::open(&d).unwrap().branch, "main");
    // A changed worktree is stamped and not packed.
    let before = packed(&d, "one");
    put(&d, "a.txt", b"two\n");
    let after = packed(&d, "two");
    assert!(before.1 == after.1, "the archive is the commit's");
    assert!(before.2[2].ends_with(&git_hex(&d)[..12]) && after.2[2].ends_with("-dirty"), "{:?} {:?}", before.2, after.2);
    // Detached, and in a linked worktree, whose .git is a file.
    git(&d, &["worktree", "add", "-q", "--detach", "../wt"]);
    assert!(packed(&d.join("../wt"), "three").1 == before.1);
}

fn git_hex(d: &Path) -> String {
    String::from_utf8(git(d, &["rev-parse", "HEAD"])).unwrap().trim().into()
}

/// This repository itself, whole.
#[test]
fn this_repository_packs_as_git_archive_does() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if !root.join(".git").exists() {
        return crate::test_fetch::skipped("this source is no git checkout");
    }
    let t = std::time::Instant::now();
    let n = is_git_archive_and_the_manifest(&root);
    let s = Source::open(&root).unwrap();
    println!("{n} files, {:?}, left out {:?}", t.elapsed(), s.left);
    // The prefix is where the tree's size is: without the exclusion the archive is some 200 MiB larger.
    assert!(s.left[0].files > 1000 && s.left[0].bytes > 100 << 20 && !s.files.keys().any(|p| p.starts_with("docs/dev/evidence/")));
}

#[test]
fn an_unpacked_archive_packs_again_byte_for_byte() {
    let d = checkout("again");
    let first = packed(&d, "one");
    for (i, plain) in [true, false].into_iter().enumerate() {
        let tree = d.parent().unwrap().join(format!("tree{i}"));
        unpack(&first.0, &tree, plain);
        // A build in place, and what a .gitignore below the root leaves out.
        put(&tree, "unaos/target/x86_64/kernel.elf", b"\x7fELF");
        put(&tree, "disk.img", b"card");
        put(&tree, "sub/local", b"");
        // Someone puts the folder back, with the old files or with others: still left out, and no edit.
        put(&tree, "docs/dev/evidence/round/log.txt", b"twelve bytes");
        put(&tree, "docs/dev/evidence/new/notes.md", b"mine");
        let second = packed(&tree, &format!("out{i}"));
        assert!(first.1 == second.1, "plain={plain}: not the same archive");
        assert_eq!(first.2, second.2);
        assert_eq!(first.2[3], "left-out 2 files 16 bytes docs/dev/evidence/");
        // The commit's own second (GIT_COMMITTER_DATE above), with git and without.
        assert_eq!((commit_time(&d), commit_time(&tree)), (Ok(1_700_000_100), Ok(1_700_000_100)));
        assert_eq!(Source::open(&tree).unwrap().branch, "-");
    }
}

#[test]
fn an_edited_tree_packs_as_it_stands_and_stays_marked() {
    let d = checkout("edited");
    let tree = d.parent().unwrap().join("tree");
    unpack(&packed(&d, "one").0, &tree, true);
    put(&tree, "a.txt", b"edited\n");
    put(&tree, "new/tool.sh", b"#!/bin/sh\n");
    put(&tree, "new/keep.img", b"brought back by the .gitignore");
    put(&tree, "new/other.img", b"ignored");
    fs::remove_file(tree.join("empty")).unwrap();
    let second = packed(&tree, "two");
    let tar = tar_core::gunzip(&second.1, ROOM).unwrap();
    let a = tar_core::read(&tar).unwrap();
    assert_eq!(a.comment, None, "the bytes are not that commit's");
    let of = |p: &str| a.members.iter().find(|m| m.path == p);
    assert_eq!(of("a.txt").unwrap().data, b"edited\n");
    assert!(of("new/tool.sh").unwrap().executable && !of("new/keep.img").unwrap().executable);
    assert!(of("empty").is_none() && of("new/other.img").is_none());
    assert!(of("tools/run.sh").unwrap().executable && !of("a.txt").unwrap().executable, "modes are the manifest's");
    assert_eq!(of("tools/link").unwrap().target, "../a.txt");
    assert!(second.2[1].ends_with(&git_hex(&d)) && second.2[2].ends_with("-dirty"), "{:?}", second.2);
    // Unpacked and packed once more with nothing changed: the same bytes, still marked.
    let third = d.parent().unwrap().join("tree3");
    unpack(&second.0, &third, true);
    let third = packed(&third, "three");
    assert!(third.1 == second.1 && third.2 == second.2);
}

#[test]
fn one_edit_of_any_kind_marks_the_tree() {
    let d = checkout("one-edit");
    let first = packed(&d, "one").0;
    let edits: [(&str, fn(&Path)); 5] = [
        ("nothing", |_| {}),
        ("a file named as the left-out folder", |t| put(t, "docs/dev/evidence", b"")),
        ("changed", |t| put(t, "a.txt", b"0ne\n")),
        ("new", |t| put(t, "new", b"")),
        ("deleted", |t| fs::remove_file(t.join("empty")).unwrap()),
    ];
    for (what, edit) in edits {
        let tree = d.parent().unwrap().join(format!("tree-{what}"));
        unpack(&first, &tree, true);
        edit(&tree);
        assert_eq!(packed(&tree, what).2[2].ends_with("-dirty"), what != "nothing", "{what}");
    }
}

#[test]
fn a_tree_that_cannot_be_packed_is_refused_by_name() {
    let d = checkout("refused");
    let top = d.parent().unwrap();
    let first = packed(&d, "one");
    let refuse = |root: &Path, room: u64, why: &str| {
        let out = top.join("refused-out");
        fs::create_dir_all(&out).unwrap();
        fs::write(out.join("SRC.TGZ"), b"another build's").unwrap();
        let e = pack(root, &out, room).unwrap_err();
        assert!(e.contains(why), "{why:?} expected: {e}");
        assert_eq!(fs::read_dir(&out).unwrap().count(), 0, "something was left on the media");
    };
    refuse(&d, 10_240, "room of 10240");
    let bare = top.join("bare");
    // Inside a checkout that is not its own: the parent's .git says nothing about it.
    refuse(&d.join("tools"), ROOM, "neither a .git nor a .src-manifest");
    assert!(commit_time(&d.join("tools")).unwrap_err().contains(MANIFEST), "a parent's checkout says nothing of this folder");
    unpack(&first.0, &bare, true);
    let good = fs::read_to_string(bare.join(MANIFEST)).unwrap();
    let line = |p: &str| good.lines().find(|l| l.split(['\t']).next().unwrap().ends_with(p)).unwrap().to_string();
    let a = line(" a.txt");
    for (from, to, why) in [
        (a.clone(), a.replace("a.txt", "../a.txt"), "leaves the tree"),
        (a.clone(), a.replace("a.txt", "/etc/passwd"), "leaves the tree"),
        (a.clone(), format!("{a}\n{a}"), "listed twice"),
        (a.clone(), a.replace("a.txt", "zz"), "out of order"),
        (a.clone(), a.replace("100644", "100600"), "no file line"),
        (a.clone(), a.replace("a.txt", "a/b"), "a file and a folder"),
        (line("tools/link"), format!("{}x", line("tools/link")), "not the one of its id"),
        (format!("{a}\n"), String::new(), "files named"),
        ("unaos-src 2".into(), "unaos-src 1".into(), "version 1"),
        ("left-out 2 16 docs/dev/evidence/\n".into(), String::new(), "`left-out` expected"),
        ("left-out 2 16 docs/dev/evidence/".into(), "left-out 2 16 docs/".into(), "this builder leaves out"),
        ("left-out 2 16 ".into(), "left-out two 16 ".into(), "no left-out line"),
        ("docs/dev/evidence.md".into(), "docs/dev/evidence/md".into(), "listed and left out"),
        ("edited no".into(), "edited maybe".into(), "maybe"),
    ] {
        fs::write(bare.join(MANIFEST), good.replacen(&from, &to, 1)).unwrap();
        refuse(&bare, ROOM, why);
    }
    fs::write(bare.join(MANIFEST), &good[..good.len() - 1]).unwrap();
    refuse(&bare, ROOM, "cut short");
    fs::write(bare.join(MANIFEST), &good).unwrap();

    // A file that is another one by the time it is packed, from the manifest and from a new file.
    for p in ["a.txt", "new.txt"] {
        put(&bare, p, b"one\n");
        let s = Source::open(&bare).unwrap();
        put(&bare, p, b"0ne\n");
        assert!(s.tar(ROOM).unwrap_err().contains("changed while"), "{p}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        put(top, "outside/c.rs", b"not ours");
        fs::remove_dir_all(bare.join("a/b")).unwrap();
        symlink(top.join("outside"), bare.join("a/b")).unwrap();
        refuse(&bare, ROOM, "a link leads out of the tree");
        fs::remove_file(bare.join("a/b")).unwrap();
        fs::remove_file(bare.join("empty")).unwrap();
        symlink("a.txt", bare.join("empty")).unwrap();
        refuse(&bare, ROOM, "a link stands where");
    }
    // What git archive would carry out and this does not, and what it leaves out in silence.
    put(&d, "sub/.gitattributes", b"*.md export-ignore\n");
    git(&d, &["add", "sub/.gitattributes"]);
    git(&d, &["commit", "-qm", "attributes"]);
    refuse(&d, ROOM, "uses export-ignore");
    git(&d, &["reset", "-q", "--hard", "HEAD~1"]);
    git(&d, &["update-index", "--add", "--cacheinfo", &format!("160000,{},vendor", git_hex(&d))]);
    git(&d, &["commit", "-qm", "submodule"]);
    refuse(&d, ROOM, "vendor: a submodule");
}
