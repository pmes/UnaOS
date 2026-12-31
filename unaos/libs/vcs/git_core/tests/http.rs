// SPDX-License-Identifier: LGPL-3.0-or-later
// M4: smart HTTP (protocol v2) clone / fetch / shallow / push against a local `git http-backend`,
// compared with git's own clone of the same URL; the dumb protocol against static files.
mod common;

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use git_core::remote::{self, CloneOptions};
use git_core::{ObjectId, Repository};

struct Server {
    child: Child,
    port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill(); // by PID, the child we spawned
        let _ = self.child.wait();
    }
}

/// None only where there is no python3 to run; a server that does not come up fails the test.
fn serve(root: &Path, mode: &str) -> Option<Server> {
    if !Command::new("python3").arg("--version").output().is_ok_and(|o| o.status.success()) {
        return None;
    }
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/http_server.py");
    let mut child = Command::new("python3").arg(script).arg(root).arg(mode).stdout(Stdio::piped()).spawn().expect("http_server.py");
    let mut line = String::new();
    std::io::BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let port = line.trim().parse().unwrap_or_else(|e| panic!("http_server.py says no port, {line:?}: {e}"));
    Some(Server { child, port })
}

fn source_repo(root: &Path) -> PathBuf {
    let work = root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    common::git(&work, &["init", "-q", "-b", "main"]);
    for c in 0..6 {
        std::fs::write(work.join("file.txt"), format!("version {c}\n").repeat(50 + c)).unwrap();
        std::fs::write(work.join(format!("f{c}.bin")), common::prng(c as u64 + 3, 2000)).unwrap();
        common::git(&work, &["add", "-A"]);
        common::git(&work, &["commit", "-q", "-m", &format!("c{c}")]);
        if c == 2 {
            common::git(&work, &["tag", "-a", "-m", "annotated", "v1.0"]);
            common::git(&work, &["branch", "side"]);
        }
    }
    common::git(&work, &["tag", "light"]);
    common::git(root, &["clone", "-q", "--bare", work.to_str().unwrap(), "src.git"]);
    let src = root.join("src.git");
    common::git(&src, &["config", "http.receivepack", "true"]);
    common::git(&src, &["config", "uploadpack.allowFilter", "true"]);
    src
}

fn object_set(dir: &Path) -> Vec<String> {
    let o = common::git(dir, &["cat-file", "--batch-all-objects", "--batch-check"]);
    let mut v: Vec<String> = String::from_utf8_lossy(&o).lines().map(String::from).collect();
    v.sort();
    v
}

#[test]
fn smart_http_clone_fetch_push() {
    let root = common::scratch("http");
    let src = source_repo(&root);
    let Some(srv) = serve(&root, "smart") else {
        common::test_fetch::skipped("python3 unavailable");
        return;
    };
    let url = format!("http://127.0.0.1:{}/src.git", srv.port);

    // 1. Bare clone: ours vs git's.
    common::git(&root, &["clone", "-q", "--bare", &url, "git-clone.git"]);
    let (repo, t) = remote::clone(&url, &root.join("ours.git"), &CloneOptions { bare: true, depth: None }).unwrap();
    let g = root.join("git-clone.git");
    let o = root.join("ours.git");
    assert_eq!(object_set(&o), object_set(&g), "object sets");
    assert_eq!(std::fs::read(o.join("packed-refs")).unwrap(), std::fs::read(g.join("packed-refs")).unwrap(), "packed-refs byte-equal");
    assert_eq!(std::fs::read(o.join("HEAD")).unwrap(), std::fs::read(g.join("HEAD")).unwrap(), "HEAD");
    let pack_of = |d: &Path| -> Vec<u8> {
        let p = std::fs::read_dir(d.join("objects/pack")).unwrap().map(|e| e.unwrap().path()).find(|p| p.extension().is_some_and(|e| e == "pack")).unwrap();
        std::fs::read(p).unwrap()
    };
    let same_pack = pack_of(&o) == pack_of(&g);
    let f = common::git_raw(&o, &["fsck", "--full", "--strict"], None);
    assert!(f.status.success(), "{}", String::from_utf8_lossy(&f.stderr));
    println!("clone: {} objects, {} pack bytes, {} requests; packed-refs/HEAD/object set equal to git clone; pack bytes identical: {same_pack}", t.objects, t.pack_bytes, t.requests);

    // 2. Shallow clone: ours vs git's --depth 1.
    common::git(&root, &["clone", "-q", "--bare", "--depth", "1", &url, "git-shallow.git"]);
    remote::clone(&url, &root.join("ours-shallow.git"), &CloneOptions { bare: true, depth: Some(1) }).unwrap();
    let (gs, os) = (root.join("git-shallow.git"), root.join("ours-shallow.git"));
    assert_eq!(object_set(&os), object_set(&gs), "shallow object sets");
    assert_eq!(std::fs::read(os.join("shallow")).unwrap(), std::fs::read(gs.join("shallow")).unwrap(), "shallow file");

    // 3. Non-bare clone checks out clean.
    let (wrepo, _) = remote::clone(&url, &root.join("ours-work"), &CloneOptions::default()).unwrap();
    assert!(!wrepo.is_dirty().unwrap());
    let st = common::git(&root.join("ours-work"), &["status", "--porcelain"]);
    assert!(st.is_empty(), "git status in our clone: {}", String::from_utf8_lossy(&st));

    // 4. Fetch: new commits upstream, negotiated with haves.
    let work = root.join("work");
    std::fs::write(work.join("file.txt"), "fetched later\n").unwrap();
    common::git(&work, &["commit", "-qam", "upstream 7"]);
    common::git(&work, &["push", "-q", src.to_str().unwrap(), "main"]);
    let t = remote::fetch(&repo, &url, "refs/heads/").unwrap();
    assert!(t.objects > 0 && t.objects < 10, "fetched {} objects (negotiation should send only new ones)", t.objects);
    let head = String::from_utf8_lossy(&common::git(&src, &["rev-parse", "main"])).trim().to_string();
    assert_eq!(repo.rev_parse("main").unwrap().to_hex(), head);
    let f = common::git_raw(&o, &["fsck", "--full"], None);
    assert!(f.status.success());
    println!("fetch: {} objects in {} bytes over {} requests", t.objects, t.pack_bytes, t.requests);

    // 5. Push: commit locally with git_core, push, server has it.
    let wr = Repository::discover(root.join("ours-work")).unwrap();
    remote::fetch(&wr, &url, "refs/remotes/origin/").unwrap();
    std::fs::write(root.join("ours-work/pushed.txt"), "from git_core\n").unwrap();
    wr.add(&[b"pushed.txt"]).unwrap();
    let who = git_core::Signature::new(b"Una", b"una@unaos", 1760000000, 0);
    // build on top of the fetched upstream main
    let upstream = wr.rev_parse("refs/remotes/origin/main").unwrap();
    let wt = wr.write_tree(&wr.index().unwrap()).unwrap();
    let c = git_core::Commit::new(wt, &[upstream], &who, &who, b"pushed by git_core\n");
    let cid = wr.write(git_core::Kind::Commit, &c.serialize()).unwrap();
    let rep = remote::push(&wr, &url, &[(&cid.to_hex(), "refs/heads/main"), (&cid.to_hex(), "refs/heads/new-branch")]).unwrap();
    assert!(rep.unpack_ok, "{rep:?}");
    assert!(rep.refs.iter().all(|(_, r)| r.is_ok()), "{rep:?}");
    assert_eq!(String::from_utf8_lossy(&common::git(&src, &["rev-parse", "main", "new-branch"])), format!("{cid}\n{cid}\n"));
    let f = common::git_raw(&src, &["fsck", "--full", "--strict"], None);
    assert!(f.status.success(), "{}", String::from_utf8_lossy(&f.stderr));
    // Non-fast-forward: refused by the client; forced, refused by the server (denyNonFastForwards)
    // and reported as `ng` through report-status.
    assert!(remote::push(&wr, &url, &[(&upstream.to_hex(), "refs/heads/main")]).is_err());
    common::git(&src, &["config", "receive.denyNonFastForwards", "true"]);
    let rep = remote::push(&wr, &url, &[(&upstream.to_hex(), "+refs/heads/main")]).unwrap();
    assert!(rep.refs.iter().any(|(_, r)| r.is_err()), "non-ff must be refused: {rep:?}");
    println!("push: report-status ok for 2 refs, server fsck clean; non-fast-forward reported ng: {:?}", rep.refs);
    let _ = ObjectId::from_hex(b"");
}

#[test]
fn dumb_http_clone() {
    let root = common::scratch("dumb");
    let src = source_repo(&root);
    // Half packed, half loose: repack, then add loose objects.
    common::git(&src, &["repack", "-adq"]);
    let work = root.join("work");
    std::fs::write(work.join("loose.txt"), "loose object\n").unwrap();
    common::git(&work, &["add", "-A"]);
    common::git(&work, &["commit", "-qm", "loose"]);
    common::git(&work, &["push", "-q", src.to_str().unwrap(), "main"]);
    common::git(&src, &["update-server-info"]);
    let Some(srv) = serve(&root, "dumb") else { return common::test_fetch::skipped("python3 unavailable") };
    let url = format!("http://127.0.0.1:{}/src.git", srv.port);
    let (_, t) = remote::dumb_clone(&url, &root.join("dumb.git")).unwrap();
    let d = root.join("dumb.git");
    let f = common::git_raw(&d, &["fsck", "--full", "--strict"], None);
    assert!(f.status.success(), "{}", String::from_utf8_lossy(&f.stderr));
    assert_eq!(String::from_utf8_lossy(&common::git(&d, &["rev-parse", "main", "v1.0", "side"])), String::from_utf8_lossy(&common::git(&src, &["rev-parse", "main", "v1.0", "side"])));
    println!("dumb clone: {} objects ({} pack bytes) over {} requests, fsck clean", t.objects, t.pack_bytes, t.requests);
}

/// The remote's HEAD names a commit, not a branch (SR2136). `behind`: no branch holds that commit;
/// `guess`: two branches do, neither git's default; `master`: three do, one of them `master`.
fn detached_repo(root: &Path, case: &str) {
    let src = source_repo(root);
    let d = root.join(format!("{case}.git"));
    std::fs::rename(&src, &d).unwrap();
    let tip = String::from_utf8_lossy(&common::git(&d, &["rev-parse", "main"])).trim().to_string();
    match case {
        "behind" => _ = common::git(&d, &["update-ref", "refs/heads/main", "main~2"]),
        c => {
            for b in ["zed", "abc", "master"].iter().filter(|b| c == "master" || **b != "master") {
                common::git(&d, &["update-ref", &format!("refs/heads/{b}"), &tip]);
            }
            common::git(&d, &["update-ref", "-d", "refs/heads/main"]);
        }
    }
    common::git(&d, &["update-ref", "--no-deref", "HEAD", &tip]);
    common::git(&d, &["update-server-info"]);
}

/// Our clone against git's of the same URL: HEAD, refs, remote and branch settings, objects, shallow.
fn same_clone(what: &str, ours: &Path, git: &Path) {
    let read = |d: &Path, f: &str| {
        let g = if d.join(".git").is_dir() { d.join(".git") } else { d.to_path_buf() };
        std::fs::read_to_string(g.join(f)).unwrap_or_default()
    };
    assert_eq!(read(ours, "HEAD"), read(git, "HEAD"), "{what}: HEAD");
    let refs = |d: &Path| String::from_utf8_lossy(&common::git_raw(d, &["show-ref", "-d"], None).stdout).into_owned();
    assert_eq!(refs(ours), refs(git), "{what}: refs");
    let cfg = |d: &Path| {
        let o = common::git_raw(d, &["config", "--local", "--get-regexp", "^(remote|branch)\\..*\\.(fetch|merge|remote)$"], None);
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    assert_eq!(cfg(ours), cfg(git), "{what}: config");
    let lines = |d: &Path| read(d, "shallow").lines().map(String::from).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(lines(ours), lines(git), "{what}: shallow boundary (as a set)");
    assert_eq!(object_set(ours), object_set(git), "{what}: object sets");
    let f = common::git_raw(ours, &["fsck", "--full", "--strict"], None);
    assert!(f.status.success(), "{what}: {}", String::from_utf8_lossy(&f.stderr));
    if ours.join(".git").is_dir() {
        assert!(common::git(ours, &["status", "--porcelain"]).is_empty(), "{what}: worktree not clean");
        assert_eq!(std::fs::read(ours.join("file.txt")).unwrap(), std::fs::read(git.join("file.txt")).unwrap(), "{what}: file.txt");
    }
}

#[test]
fn clone_of_a_detached_head_is_gits() {
    for case in ["behind", "guess", "master"] {
        let root = common::scratch(&format!("detached-{case}"));
        detached_repo(&root, case);
        let Some(srv) = serve(&root, "smart") else { return common::test_fetch::skipped("python3 unavailable") };
        let url = format!("http://127.0.0.1:{}/{case}.git", srv.port);
        for (bare, depth) in [(true, None), (true, Some(1)), (false, None), (false, Some(1))] {
            let what = format!("{case} bare={bare} depth={depth:?}");
            let (g, o) = (root.join(format!("git {what}")), root.join(format!("ours {what}")));
            let mut args = vec!["clone", "-q"];
            if bare {
                args.push("--bare");
            }
            if depth.is_some() {
                args.extend(["--depth", "1"]);
            }
            args.extend([&*url, g.to_str().unwrap()]);
            common::git(&root, &args);
            remote::clone(&url, &o, &CloneOptions { bare, depth }).unwrap();
            same_clone(&what, &o, &g);
        }
    }
}

#[test]
fn dumb_clone_of_a_detached_head_is_gits() {
    for case in ["behind", "guess", "master"] {
        let root = common::scratch(&format!("dumb-detached-{case}"));
        detached_repo(&root, case);
        let Some(srv) = serve(&root, "dumb") else { return common::test_fetch::skipped("python3 unavailable") };
        let url = format!("http://127.0.0.1:{}/{case}.git", srv.port);
        let (g, o) = (root.join("git.git"), root.join("ours.git"));
        common::git(&root, &["clone", "-q", "--bare", &url, "git.git"]);
        remote::dumb_clone(&url, &o).unwrap();
        same_clone(case, &o, &g);
        // A HEAD that names a path outside refs/ is not followed.
        std::fs::write(root.join(format!("{case}.git/HEAD")), "ref: refs/heads/../../../evil\n").unwrap();
        remote::dumb_clone(&url, &root.join("evil.git")).unwrap();
        assert_eq!(std::fs::read_to_string(root.join("evil.git/HEAD")).unwrap(), "ref: refs/heads/main\n");
    }
}

/// This repository's own history (a depth-50 bare clone of itself) cloned over smart HTTP by
/// git and by git_core: object sets, packed-refs, HEAD and shallow boundary byte-equal. Twice: with
/// HEAD on a branch, then with HEAD detached on a commit no branch holds, whatever the checkout is on.
#[test]
fn smart_http_clone_of_self() {
    let root = common::scratch("httpself");
    let url0 = format!("file://{}", common::self_repo().display());
    let o = common::git_raw(&root, &["clone", "-q", "--bare", "--no-local", "--single-branch", "--depth", "50", &url0, "self.git"], None);
    if !o.status.success() {
        common::test_fetch::skipped("self clone failed");
        return;
    }
    let me = root.join("self.git");
    let tip = String::from_utf8_lossy(&common::git(&me, &["rev-parse", "HEAD"])).trim().to_string();
    for b in String::from_utf8_lossy(&common::git(&me, &["for-each-ref", "--format=%(refname)", "refs/heads"])).lines() {
        common::git(&me, &["update-ref", "--no-deref", "HEAD", &tip]);
        common::git(&me, &["update-ref", "-d", b]);
    }
    common::git(&me, &["update-ref", "refs/heads/trunk", &tip]);
    common::git(&me, &["symbolic-ref", "HEAD", "refs/heads/trunk"]);
    let Some(srv) = serve(&root, "smart") else { return common::test_fetch::skipped("python3 unavailable") };
    let url = format!("http://127.0.0.1:{}/self.git", srv.port);
    self_clone(&root, &url, "branch");
    common::git(&me, &["update-ref", "--no-deref", "HEAD", &tip]);
    common::git(&me, &["update-ref", "refs/heads/trunk", &format!("{tip}~3")]);
    self_clone(&root, &url, "detached");
    assert_eq!(std::fs::read_to_string(root.join("ours-detached.git/HEAD")).unwrap(), format!("{tip}\n"));
}

fn self_clone(root: &Path, url: &str, case: &str) {
    let (g, o) = (root.join(format!("git-{case}.git")), root.join(format!("ours-{case}.git")));
    common::git(root, &["clone", "-q", "--bare", url, g.to_str().unwrap()]);
    let t0 = std::time::Instant::now();
    let (_, t) = remote::clone(url, &o, &CloneOptions { bare: true, depth: None }).unwrap();
    let el = t0.elapsed();
    assert_eq!(object_set(&o), object_set(&g));
    for f in ["packed-refs", "HEAD"] {
        assert_eq!(std::fs::read(o.join(f)).ok(), std::fs::read(g.join(f)).ok(), "{f}");
    }
    // git 2.43 writes the shallow boundary it is sent from a shallow server with repeated lines
    // (the server repeats them per `deepen` pass); the set is the claim, ours is sorted + unique.
    let set = |d: &Path| -> std::collections::BTreeSet<String> {
        std::fs::read_to_string(d.join("shallow")).unwrap_or_default().lines().map(String::from).collect()
    };
    assert_eq!(set(&o), set(&g), "shallow boundary (as a set)");
    let pk = |d: &Path| {
        let p = std::fs::read_dir(d.join("objects/pack")).unwrap().map(|e| e.unwrap().path()).find(|p| p.extension().is_some_and(|e| e == "pack")).unwrap();
        std::fs::read(p).unwrap()
    };
    let same = pk(&o) == pk(&g);
    let f = common::git_raw(&o, &["fsck", "--full"], None);
    assert!(f.status.success(), "{}", String::from_utf8_lossy(&f.stderr));
    println!("self over HTTP, {case}: {} objects, {} pack bytes in {el:?}; object set, packed-refs, HEAD, shallow equal to git clone; pack bytes identical: {same}", t.objects, t.pack_bytes);
}
