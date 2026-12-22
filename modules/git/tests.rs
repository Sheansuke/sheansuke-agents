//! Tests of the Git changes view on isolated temporary repositories (real `git`, no agent, provider or network).
//! Every repository lives under a temporary folder with its own HOME, so the tester's Git configuration never leaks in.
//! A test that needs `git` prints a note and returns when it is not installed.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

static N: AtomicUsize = AtomicUsize::new(0);
struct Tmp(PathBuf);
impl Drop for Tmp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
impl Tmp { fn p(&self, rel: &str) -> PathBuf { rel.split('/').fold(self.0.clone(), |p, part| p.join(part)) } }
fn tmp() -> Tmp {
    let dir = std::env::temp_dir().join(format!("sheansuke-git-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("home")).unwrap();
    Tmp(refs::real(&dir).unwrap())
}

fn isolated(t: &Tmp) -> Vec<(String, String)> {
    let home = t.p("home").to_string_lossy().into_owned();
    vec![("HOME".into(), home.clone()), ("USERPROFILE".into(), home.clone()), ("XDG_CONFIG_HOME".into(), format!("{home}/.config")), ("GIT_CONFIG_NOSYSTEM".into(), "1".into()), ("GIT_CONFIG_GLOBAL".into(), format!("{home}/.gitconfig"))]
}
fn ctx(t: &Tmp) -> Option<Ctx> {
    let Some(git) = find_git() else { eprintln!("git is not installed: test skipped"); return None };
    Some(Ctx { git, env: isolated(t) })
}
macro_rules! need { ($t:expr) => { match ctx($t) { Some(c) => c, None => return } } }

/// Plain git for setting a repository up (and for the "does the attack work without our guards" controls).
fn git_in(t: &Tmp, dir: &Path, list: &[&str]) -> String {
    let mut command = Command::new(find_git().unwrap());
    for (k, v) in isolated(t) { command.env(k, v); }
    command.env("GIT_AUTHOR_NAME", "T").env("GIT_AUTHOR_EMAIL", "t@t").env("GIT_COMMITTER_NAME", "T").env("GIT_COMMITTER_EMAIL", "t@t").env("GIT_TERMINAL_PROMPT", "0");
    let out = command.args(["-c", "protocol.file.allow=always"]).args(list).current_dir(dir).output().unwrap();
    assert!(out.status.success(), "git {list:?} failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}
fn write(path: &Path, text: &str) { fs::create_dir_all(path.parent().unwrap()).unwrap(); fs::write(path, text).unwrap(); }
fn repo(t: &Tmp, name: &str) -> PathBuf {
    let dir = t.p(name);
    fs::create_dir_all(&dir).unwrap();
    git_in(t, &dir, &["init", "-q", "-b", "main"]);
    refs::real(&dir).unwrap()
}
fn commit_all(t: &Tmp, dir: &Path, message: &str) { git_in(t, dir, &["add", "-A"]); git_in(t, dir, &["commit", "-q", "-m", message]); }
fn roots_of(list: &[(&str, &str, &Path)]) -> Vec<Root> { list.iter().map(|(origin, alias, path)| Root { alias: (*alias).into(), path: refs::real(path).unwrap(), origin: (*origin).into() }).collect() }
fn one(path: &Path) -> Vec<Root> { roots_of(&[("department", "", path)]) }
fn card_of(c: &Ctx, roots: &[Root]) -> RepoCard { let o = overview_with(c, roots, String::new()); assert_eq!(o.repos.len(), 1, "{:?}", o.repos); o.repos.into_iter().next().unwrap() }
fn paths(list: &[Change]) -> Vec<&str> { list.iter().map(|c| c.path.as_str()).collect() }
fn id_of(c: &Ctx, roots: &[Root]) -> String { overview_with(c, roots, String::new()).repos[0].id.clone() }

/// Repository tree snapshot, excluding Git's transient background maintenance lock.
fn snapshot(root: &Path) -> std::collections::BTreeMap<String, (u64, u128, u64)> {
    use std::hash::{Hash, Hasher};
    fn walk(base: &Path, dir: &Path, out: &mut std::collections::BTreeMap<String, (u64, u128, u64)>) {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let rel = path.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
            // Git's background maintenance can create and remove this lock independently of our read.
            if rel == ".git/objects/maintenance.lock" { continue; }
            let meta = fs::symlink_metadata(&path).unwrap_or_else(|e| panic!("cannot inspect {}: {e}", path.display()));
            if meta.is_dir() { out.insert(format!("{rel}/"), (0, 0, 0)); walk(base, &path, out); continue; }
            let bytes = if meta.file_type().is_symlink() { fs::read_link(&path).unwrap().to_string_lossy().into_owned().into_bytes() } else { fs::read(&path).unwrap() };
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            bytes.hash(&mut hasher);
            let modified = meta.modified().ok().and_then(|m| m.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
            out.insert(rel, (meta.len(), modified, hasher.finish()));
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(root, root, &mut out);
    out
}

// ---------------------------------------------------------------------------------------------------------------
// What is shown

#[test]
fn a_folder_without_a_repository_is_a_neutral_state() {
    let t = tmp();
    let c = need!(&t);
    write(&t.p("plain/a.txt"), "x");
    let o = overview_with(&c, &one(&t.p("plain")), "git version".into());
    assert!(o.git.available && o.repos.is_empty() && o.without_git.len() == 1 && o.without_git[0].key == "department");
}

#[test]
fn a_repository_without_commits_shows_staged_and_untracked() {
    let t = tmp();
    let c = need!(&t);
    let dir = repo(&t, "fresh");
    write(&dir.join("a.txt"), "hello\nworld\n");
    git_in(&t, &dir, &["add", "a.txt"]);
    write(&dir.join("b.txt"), "later\n");
    let roots = one(&dir);
    let view = detail_with(&c, &roots, &id_of(&c, &roots)).unwrap();
    assert_eq!(view.card.state, "ok");
    assert!(view.card.head.unborn && view.card.head.branch.as_deref() == Some("main") && !view.card.head.detached);
    assert_eq!(paths(&view.staged), ["a.txt"]);
    assert_eq!(view.staged[0].status, "added");
    assert_eq!(paths(&view.untracked), ["b.txt"]);
    let staged = diff_with(&c, &roots, &view.card.id, "staged", "a.txt").unwrap();
    assert_eq!((staged.kind, staged.added, staged.removed), ("text", 2, 0), "{}", staged.text);
    assert!(staged.text.contains("+hello"));
    let untracked = diff_with(&c, &roots, &view.card.id, "untracked", "b.txt").unwrap();
    assert_eq!((untracked.kind, untracked.added), ("text", 1));
    assert!(untracked.text.contains("+later") && untracked.text.starts_with("--- /dev/null"));
}

#[test]
fn staged_unstaged_both_deleted_untracked_and_ignored_are_told_apart() {
    let t = tmp();
    let c = need!(&t);
    let dir = repo(&t, "proj");
    for f in ["one.txt", "two.txt", "three.txt", "four.txt", "five.txt"] { write(&dir.join(f), &format!("{f}\nline\n")); }
    write(&dir.join(".gitignore"), "*.log\n");
    commit_all(&t, &dir, "base");
    write(&dir.join("one.txt"), "one.txt\nchanged\n");                 // unstaged
    write(&dir.join("two.txt"), "two.txt\nstaged\n"); git_in(&t, &dir, &["add", "two.txt"]); // staged
    write(&dir.join("five.txt"), "five.txt\nstaged\n"); git_in(&t, &dir, &["add", "five.txt"]);
    write(&dir.join("five.txt"), "five.txt\nstaged\nand more\n");        // both
    fs::remove_file(dir.join("three.txt")).unwrap();                    // deleted, unstaged
    git_in(&t, &dir, &["rm", "-q", "four.txt"]);                        // deleted, staged
    write(&dir.join("new.txt"), "new\n"); git_in(&t, &dir, &["add", "new.txt"]); // added
    write(&dir.join("loose.txt"), "loose\n");
    write(&dir.join("fresh/inner.txt"), "inner\n");
    write(&dir.join("debug.log"), "ignored\n");
    let roots = one(&dir);
    let id = id_of(&c, &roots);
    let v = detail_with(&c, &roots, &id).unwrap();
    assert_eq!(paths(&v.staged), ["five.txt", "four.txt", "new.txt", "two.txt"]);
    assert_eq!(v.staged.iter().map(|c| c.status).collect::<Vec<_>>(), ["modified", "deleted", "added", "modified"]);
    assert_eq!(paths(&v.unstaged), ["five.txt", "one.txt", "three.txt"]);
    assert_eq!(v.unstaged[2].status, "deleted");
    assert_eq!(paths(&v.untracked), ["fresh", "loose.txt"], "the new folder is collapsed and the ignored file is not shown");
    assert!(v.untracked[0].dir);
    assert_eq!((v.card.counts.staged, v.card.counts.unstaged, v.card.counts.untracked, v.card.counts.conflicts), (4, 3, 2, 0));
    // A file in both sections has a different diff in each.
    let staged = diff_with(&c, &roots, &id, "staged", "five.txt").unwrap();
    let unstaged = diff_with(&c, &roots, &id, "unstaged", "five.txt").unwrap();
    assert!(staged.text.contains("+staged") && !staged.text.contains("+and more"));
    assert!(unstaged.text.contains("+and more") && !unstaged.text.contains("+staged"));
    let gone = diff_with(&c, &roots, &id, "unstaged", "three.txt").unwrap();
    assert_eq!((gone.kind, gone.removed), ("text", 2));
    assert_eq!(diff_with(&c, &roots, &id, "untracked", "fresh").unwrap().kind, "folder");
}

#[test]
fn a_rename_is_shown_as_a_deletion_plus_an_addition() {
    let t = tmp();
    let c = need!(&t);
    let dir = repo(&t, "r");
    write(&dir.join("old.txt"), "same content here\n");
    commit_all(&t, &dir, "base");
    git_in(&t, &dir, &["mv", "old.txt", "new.txt"]);
    let roots = one(&dir);
    let v = detail_with(&c, &roots, &id_of(&c, &roots)).unwrap();
    assert_eq!((paths(&v.staged), v.staged.iter().map(|c| c.status).collect::<Vec<_>>()), (vec!["new.txt", "old.txt"], vec!["added", "deleted"]));
}

#[test]
fn detached_head_upstream_counts_and_operations() {
    let t = tmp();
    let c = need!(&t);
    let dir = repo(&t, "d");
    write(&dir.join("a.txt"), "1\n");
    commit_all(&t, &dir, "one");
    git_in(&t, &t.0, &["init", "-q", "--bare", "remote.git"]);
    git_in(&t, &dir, &["remote", "add", "origin", t.p("remote.git").to_str().unwrap()]);
    git_in(&t, &dir, &["push", "-q", "-u", "origin", "main"]);
    write(&dir.join("a.txt"), "2\n");
    commit_all(&t, &dir, "two");
    let roots = one(&dir);
    let card = card_of(&c, &roots);
    assert_eq!((card.upstream.as_deref(), card.ahead, card.behind), (Some("origin/main"), Some(1), Some(0)));
    assert!(card.head.branch.as_deref() == Some("main") && card.operation.is_none());
    git_in(&t, &dir, &["checkout", "-q", "--detach", "HEAD~1"]);
    let card = card_of(&c, &roots);
    assert!(card.head.detached && card.head.branch.is_none());
    assert_eq!(card.head.short_oid.as_deref().map(str::len), Some(7));
}

#[test]
fn conflicts_are_listed_without_a_diff_and_the_merge_is_flagged() {
    let t = tmp();
    let c = need!(&t);
    let dir = repo(&t, "m");
    write(&dir.join("f.txt"), "base\n");
    commit_all(&t, &dir, "base");
    git_in(&t, &dir, &["checkout", "-q", "-b", "other"]);
    write(&dir.join("f.txt"), "other\n"); commit_all(&t, &dir, "other");
    git_in(&t, &dir, &["checkout", "-q", "main"]);
    write(&dir.join("f.txt"), "main\n"); commit_all(&t, &dir, "main");
    let merge = Command::new(find_git().unwrap()).args(["merge", "other"]).current_dir(&dir).envs(isolated(&t)).env("GIT_AUTHOR_NAME", "T").env("GIT_AUTHOR_EMAIL", "t@t").env("GIT_COMMITTER_NAME", "T").env("GIT_COMMITTER_EMAIL", "t@t").output().unwrap();
    assert!(!merge.status.success(), "the merge must conflict");
    let roots = one(&dir);
    let id = id_of(&c, &roots);
    let v = detail_with(&c, &roots, &id).unwrap();
    assert_eq!((paths(&v.conflicts), v.card.counts.conflicts, v.card.operation), (vec!["f.txt"], 1, Some("merge")));
    assert!(v.staged.is_empty() && v.unstaged.is_empty());
    assert_eq!(diff_with(&c, &roots, &id, "conflict", "f.txt").unwrap().kind, "conflict");
}

#[test]
fn a_submodule_is_a_row_without_a_diff_and_is_not_entered() {
    let t = tmp();
    let c = need!(&t);
    let inner = repo(&t, "inner");
    write(&inner.join("i.txt"), "i\n");
    commit_all(&t, &inner, "i");
    let outer = repo(&t, "outer");
    write(&outer.join("o.txt"), "o\n");
    commit_all(&t, &outer, "o");
    git_in(&t, &outer, &["submodule", "add", "-q", inner.to_str().unwrap(), "sub"]);
    commit_all(&t, &outer, "add sub");
    write(&outer.join("sub/i.txt"), "changed inside\n");
    git_in(&t, &outer.join("sub"), &["commit", "-q", "-am", "inside"]);
    write(&outer.join("sub/loose.txt"), "dirty inside\n");
    let roots = one(&outer);
    let id = id_of(&c, &roots);
    let v = detail_with(&c, &roots, &id).unwrap();
    assert_eq!(v.card.state, "ok", "{:?}", v.card.problem);
    let sub: Vec<_> = v.unstaged.iter().filter(|c| c.submodule).collect();
    assert_eq!((sub.len(), sub[0].path.as_str()), (1, "sub"), "the new commit of the submodule is one row");
    assert!(v.untracked.is_empty(), "files inside the submodule are not listed");
    assert_eq!(diff_with(&c, &roots, &id, "unstaged", "sub").unwrap().kind, "submodule");
}

#[test]
fn binary_big_and_untracked_files_get_an_explicit_state() {
    let t = tmp();
    let c = need!(&t);
    let dir = repo(&t, "b");
    fs::write(dir.join("img.bin"), [0u8, 1, 2, 3, 0, 9]).unwrap();
    let long: String = (0..4000).map(|i| format!("line {i} {}\n", "x".repeat(190))).collect();
    write(&dir.join("big.txt"), &long);
    let many: String = (0..9000).map(|i| format!("{i}\n")).collect();
    write(&dir.join("many.txt"), &many);
    commit_all(&t, &dir, "base");
    fs::write(dir.join("img.bin"), [0u8, 1, 2, 3, 0, 10]).unwrap();
    write(&dir.join("big.txt"), &long.replace("line", "LINE"));
    write(&dir.join("many.txt"), &many.replace('1', "2"));
    fs::write(dir.join("new.bin"), [0u8, 1, 2]).unwrap();
    write(&dir.join("huge.txt"), &"y".repeat(300_000));
    write(&dir.join("tail.txt"), "no newline");
    fs::write(dir.join("latin.txt"), [0xE9u8, 0xE8]).unwrap();
    let roots = one(&dir);
    let id = id_of(&c, &roots);
    assert_eq!(diff_with(&c, &roots, &id, "unstaged", "img.bin").unwrap().kind, "binary");
    let bytes_cut = diff_with(&c, &roots, &id, "unstaged", "big.txt").unwrap();
    assert!(bytes_cut.truncated && bytes_cut.kind == "text" && bytes_cut.text.len() <= MAX_DIFF_BYTES && bytes_cut.text.ends_with('\n'));
    let lines_cut = diff_with(&c, &roots, &id, "unstaged", "many.txt").unwrap();
    assert!(lines_cut.truncated && lines_cut.text.lines().count() <= MAX_DIFF_LINES + 1);
    assert_eq!(diff_with(&c, &roots, &id, "untracked", "new.bin").unwrap().kind, "binary");
    assert_eq!(diff_with(&c, &roots, &id, "untracked", "latin.txt").unwrap().kind, "binary");
    let huge = diff_with(&c, &roots, &id, "untracked", "huge.txt").unwrap();
    assert_eq!((huge.kind, huge.size, huge.text.as_str()), ("tooBig", Some(300_000), ""));
    let tail = diff_with(&c, &roots, &id, "untracked", "tail.txt").unwrap();
    assert!(tail.text.contains("+no newline\n\\ No newline at end of file"));
}

#[test]
fn a_very_long_list_is_cut_but_still_counted() {
    let t = tmp();
    let c = need!(&t);
    let dir = repo(&t, "l");
    write(&dir.join("seed.txt"), "s\n");
    commit_all(&t, &dir, "base");
    for i in 0..1100 { fs::write(dir.join(format!("f{i:04}.txt")), "x").unwrap(); }
    let roots = one(&dir);
    let v = detail_with(&c, &roots, &id_of(&c, &roots)).unwrap();
    assert_eq!((v.card.counts.untracked, v.untracked.len(), v.card.truncated), (1100, MAX_ENTRIES, true));
}

// ---------------------------------------------------------------------------------------------------------------
// Sensitive files, odd names and hostile requests

#[test]
fn credentials_are_listed_but_their_diff_is_never_read() {
    let t = tmp();
    let c = need!(&t);
    let dir = repo(&t, "s");
    write(&dir.join(".env"), "TOKEN=old\n");
    write(&dir.join("ok.txt"), "a\n");
    commit_all(&t, &dir, "base");
    write(&dir.join(".env"), "TOKEN=SUPER-SECRET-VALUE\n");
    write(&dir.join("deploy.pem"), "-----BEGIN PRIVATE KEY-----\n");
    let roots = one(&dir);
    let id = id_of(&c, &roots);
    let v = detail_with(&c, &roots, &id).unwrap();
    assert!(v.unstaged.iter().any(|c| c.path == ".env" && c.sensitive) && v.untracked.iter().any(|c| c.path == "deploy.pem" && c.sensitive));
    for (side, path) in [("unstaged", ".env"), ("untracked", "deploy.pem")] {
        let d = diff_with(&c, &roots, &id, side, path).unwrap();
        assert_eq!((d.kind, d.text.as_str()), ("sensitive", ""));
    }
    assert!(!serde_json::to_string(&v).unwrap().contains("SUPER-SECRET"));
}

#[test]
fn unusual_names_round_trip_and_hostile_paths_are_refused() {
    let t = tmp();
    let c = need!(&t);
    let dir = repo(&t, "n");
    write(&dir.join("seed.txt"), "s\n");
    commit_all(&t, &dir, "base");
    let mut names = vec!["with space.txt".to_owned(), "ñandú é.txt".to_owned(), "-rf.txt".to_owned(), "--output=pwned".to_owned(), "(paren).txt".to_owned(), "dir with space/in ner.txt".to_owned()];
    if cfg!(unix) { names.extend(["quote\".txt".to_owned(), "star*.txt".to_owned(), "q?.txt".to_owned(), ":(top)*".to_owned(), "new\nline.txt".to_owned(), "back\\slash.txt".to_owned()]); }
    for n in &names { write(&dir.join(n), &format!("content of {}\n", n.len())); }
    let roots = one(&dir);
    let id = id_of(&c, &roots);
    let v = detail_with(&c, &roots, &id).unwrap();
    for n in &names {
        let top = n.split('/').next().unwrap();
        let shown = v.untracked.iter().find(|c| c.path == top).unwrap_or_else(|| panic!("{n} missing in {:?}", paths(&v.untracked)));
        if shown.dir { continue; }
        let d = diff_with(&c, &roots, &id, "untracked", &shown.path).unwrap();
        assert_eq!(d.kind, "text", "{n}");
    }
    // The same names as tracked changes go through the pathspec guard (literal, after `--`).
    commit_all(&t, &dir, "names");
    let flat: Vec<&String> = names.iter().filter(|n| !n.contains('/')).collect();
    for n in &flat { write(&dir.join(n), "changed now\n"); }
    let v = detail_with(&c, &roots, &id).unwrap();
    for n in &flat {
        let d = diff_with(&c, &roots, &id, "unstaged", n).unwrap_or_else(|e| panic!("{n}: {e:?}"));
        assert!(d.text.contains("+changed now"), "{n}: {}", d.text);
    }
    assert_eq!(v.card.counts.unstaged, flat.len());
    for hostile in ["../seed.txt", "/etc/passwd", ":(top)seed.txt", ":(glob)**", ":!seed.txt", "--output=pwned2", ".", "*", "seed.txt/../seed.txt", "C:\\Windows\\win.ini", "", "nothing-here.txt"] {
        for side in ["staged", "unstaged", "untracked", "conflict", "bogus"] {
            assert_eq!(diff_with(&c, &roots, &id, side, hostile).unwrap_err().code, "notChanged", "{side} {hostile}");
        }
    }
    assert!(diff_with(&c, &roots, &id, "unstaged", "a\0b").is_err());
    assert!(!t.p("pwned").exists() && !t.p("pwned2").exists() && !dir.join("pwned2").exists() && !dir.join("pwned").exists(), "no request may create a file");
    assert_eq!(diff_with(&c, &roots, "nope", "unstaged", "seed.txt").unwrap_err().code, "repoNotFound");
}

#[cfg(unix)]
#[test]
fn links_are_never_followed_to_read_a_file() {
    let t = tmp();
    let c = need!(&t);
    let dir = repo(&t, "k");
    write(&dir.join("seed.txt"), "s\n");
    commit_all(&t, &dir, "base");
    write(&t.p("outside/secret.txt"), "OUTSIDE-SECRET\n");
    std::os::unix::fs::symlink(t.p("outside/secret.txt"), dir.join("file-link")).unwrap();
    std::os::unix::fs::symlink(t.p("outside"), dir.join("dir-link")).unwrap();
    let roots = one(&dir);
    let id = id_of(&c, &roots);
    let v = detail_with(&c, &roots, &id).unwrap();
    assert!(paths(&v.untracked).contains(&"file-link") && paths(&v.untracked).contains(&"dir-link"));
    for name in ["file-link", "dir-link"] {
        let d = diff_with(&c, &roots, &id, "untracked", name).unwrap();
        assert_eq!((d.kind, d.text.as_str()), ("symlink", ""), "{name}");
    }
    assert_eq!(diff_with(&c, &roots, &id, "untracked", "dir-link/secret.txt").unwrap_err().code, "notChanged");
}

// ---------------------------------------------------------------------------------------------------------------
// Which repository, how much of it

#[test]
fn only_the_assigned_part_of_a_bigger_repository_is_listed() {
    let t = tmp();
    let c = need!(&t);
    let dir = repo(&t, "big");
    write(&dir.join("a/x.txt"), "x\n"); write(&dir.join("b/y.txt"), "y\n"); write(&dir.join("top.txt"), "t\n");
    commit_all(&t, &dir, "base");
    write(&dir.join("a/x.txt"), "x2\n"); write(&dir.join("b/y.txt"), "y2\n"); write(&dir.join("top.txt"), "t2\n"); write(&dir.join("b/new.txt"), "n\n");
    let only_a = roots_of(&[("folder:1", "a", &dir.join("a"))]);
    let id = id_of(&c, &only_a);
    let v = detail_with(&c, &only_a, &id).unwrap();
    assert!(v.card.limited && v.card.sources[0].scope == "a");
    assert_eq!(paths(&v.unstaged), ["a/x.txt"]);
    assert!(v.untracked.is_empty());
    assert_eq!(diff_with(&c, &only_a, &id, "unstaged", "b/y.txt").unwrap_err().code, "notChanged", "a path outside the assigned folder is not served");
    assert_eq!(diff_with(&c, &only_a, &id, "unstaged", "top.txt").unwrap_err().code, "notChanged");
    // Two assigned folders of one repository are one entry and both are listed.
    let both = roots_of(&[("folder:1", "a", &dir.join("a")), ("folder:2", "b", &dir.join("b"))]);
    let o = overview_with(&c, &both, String::new());
    assert_eq!(o.repos.len(), 1);
    assert_eq!(o.repos[0].sources.len(), 2);
    let v = detail_with(&c, &both, &o.repos[0].id).unwrap();
    assert_eq!(paths(&v.unstaged), ["a/x.txt", "b/y.txt"]);
    assert_eq!(paths(&v.untracked), ["b/new.txt"]);
    // The repository's own top folder: nothing is limited.
    let top = one(&dir);
    let v = detail_with(&c, &top, &id_of(&c, &top)).unwrap();
    assert!(!v.card.limited);
    assert_eq!(v.unstaged.len(), 3);
}

#[test]
fn several_repositories_and_a_folder_that_holds_repositories() {
    let t = tmp();
    let c = need!(&t);
    let one_repo = repo(&t, "work/alpha");
    let two_repo = repo(&t, "work/beta");
    write(&one_repo.join("a.txt"), "a\n"); write(&two_repo.join("b.txt"), "b\n");
    write(&t.p("work/notes/readme.txt"), "plain folder\n");
    // A repo nested two levels down is NOT looked for.
    repo(&t, "work/deep/gamma");
    let holder = roots_of(&[("department", "", &t.p("work"))]);
    let o = overview_with(&c, &holder, String::new());
    let mut names: Vec<_> = o.repos.iter().map(|r| r.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["alpha", "beta"]);
    assert!(o.repos.iter().all(|r| r.id.starts_with("department#") && r.sources[0].label.len() >= 4));
    let alpha = o.repos.iter().find(|r| r.name == "alpha").unwrap();
    assert_eq!(detail_with(&c, &holder, &alpha.id).unwrap().untracked.len(), 1);
    // A department with a plain folder, two repositories and an empty department folder at once.
    let mix = roots_of(&[("department", "", &t.p("home")), ("folder:1", "alpha", &one_repo), ("folder:2", "notes", &t.p("work/notes")), ("folder:3", "beta", &two_repo)]);
    let o = overview_with(&c, &mix, String::new());
    assert_eq!(o.repos.len(), 2);
    assert!(o.without_git.iter().any(|f| f.key == "folder:2") && o.without_git.iter().any(|f| f.key == "department"));
}

#[test]
fn a_linked_worktree_and_a_bare_repository_are_recognised() {
    let t = tmp();
    let c = need!(&t);
    let main = repo(&t, "main-repo");
    write(&main.join("a.txt"), "a\n");
    commit_all(&t, &main, "base");
    git_in(&t, &main, &["worktree", "add", "-q", "-b", "side", t.p("linked").to_str().unwrap()]);
    write(&t.p("linked/new.txt"), "n\n");
    let roots = one(&t.p("linked"));
    let v = detail_with(&c, &roots, &id_of(&c, &roots)).unwrap();
    assert_eq!((v.card.worktree_of.as_deref(), v.card.head.branch.as_deref()), (Some("main-repo"), Some("side")));
    assert_eq!(paths(&v.untracked), ["new.txt"]);
    git_in(&t, &t.0, &["init", "-q", "--bare", "bare.git"]);
    let o = overview_with(&c, &one(&t.p("bare.git")), String::new());
    assert_eq!(o.repos.len(), 1);
    assert_eq!((o.repos[0].state, o.repos[0].problem.as_ref().map(|p| p.code)), ("error", Some("bare")));
}

#[test]
fn active_context_resolves_only_registered_worktrees_under_the_department_managed_folder(){
    let t=tmp();
    let c=need!(&t);
    let department=t.p("department");fs::create_dir_all(&department).unwrap();
    let source=repo(&t,"source/project");
    write(&source.join("base.txt"),"base\n");commit_all(&t,&source,"base");
    let target=department.join("worktrees").join("project-source").join("one");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    git_in(&t,&source,&["worktree","add","-q","-b","feature/one",target.to_str().unwrap(),"main"]);
    let roots=roots_of(&[("department","",&department),("folder:source","source",&source)]);
    let id=worktree_id(&target,&department).unwrap();
    assert_eq!(managed_worktree_path_with(&c,&roots,&id).unwrap(),Some(refs::real(&target).unwrap()));
    let outside=t.p("outside-worktree");
    git_in(&t,&source,&["worktree","add","-q","-b","feature/outside",outside.to_str().unwrap(),"main"]);
    assert!(worktree_id(&outside,&department).is_none());
}

#[test]
fn task_location_reads_the_selected_checkout_head_without_changing_it() {
    let t=tmp();
    let c=need!(&t);
    let department=t.p("department");fs::create_dir_all(&department).unwrap();
    let source=repo(&t,"source/project");
    let roots=roots_of(&[("department","",&department),("folder:source","source",&source)]);
    let unborn=task_location_with(&c,&roots,"folder:source",None).unwrap();
    assert_eq!(unborn.branch.as_deref(),Some("main"));
    assert!(unborn.base_commit.is_none());
    write(&source.join("base.txt"),"base\n");commit_all(&t,&source,"base");
    let main=task_location_with(&c,&roots,"folder:source",None).unwrap();
    let target=department.join("worktrees").join("project-source").join("one");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    git_in(&t,&source,&["worktree","add","-q","-b","feature/one",target.to_str().unwrap(),"main"]);
    write(&target.join("change.txt"),"change\n");commit_all(&t,&target,"change");
    let id=worktree_id(&target,&department).unwrap();
    let selected=task_location_with(&c,&roots,"folder:source",Some(&id)).unwrap();
    assert_eq!(selected.branch.as_deref(),Some("feature/one"));
    assert_ne!(selected.base_commit,main.base_commit);
    assert_eq!(Path::new(&selected.worktree_path),refs::real(&target).unwrap());
    assert!(task_location_with(&c,&roots,"folder:wrong",Some(&id)).is_err());
    assert_eq!(task_location_with(&c,&roots,"folder:source",None).unwrap().base_commit,main.base_commit);
}

#[test]
fn automatic_git_queries_reject_scripts_unsafe_configuration_and_parent_repositories() {
    let t = tmp();
    let _ctx = need!(&t);
    let dir = repo(&t, "queries");
    let sub = dir.join("sub");
    fs::create_dir(&sub).unwrap();
    assert!(automatic_query("git status --short",&dir,&one(&dir)).is_some());
    for cmd in ["git diff --name-only", "git branch --show-current", "git rev-parse --show-toplevel", "git log -5 --oneline"] {
        assert!(automatic_query(cmd,&dir,&one(&dir)).is_some(),"{cmd}");
    }
    assert!(automatic_query("git status",&sub,&one(&sub)).is_none());
    for cmd in ["git push", "git status & echo hi", "npm test", "git diff", "git log -5 --oneline --all", "git branch -D main", "gh pr create", "git diff --name-only > file"] {
        assert!(automatic_query(cmd,&dir,&one(&dir)).is_none());
    }
    git_in(&t,&dir,&["config","filter.example.clean","example"]);
    assert!(automatic_query("git diff --stat",&dir,&one(&dir)).is_none());
}

#[test]
fn delivery_reviews_commits_and_blocks_unsafe_cleanup_without_network() {
    let t=tmp();
    let c=need!(&t);
    let department=t.p("department");fs::create_dir_all(&department).unwrap();
    let source=repo(&t,"source/project");
    write(&source.join("base.txt"),"base\n");
    write(&source.join(".gitignore"),"ignored.txt\n");
    commit_all(&t,&source,"base");
    git_in(&t,&source,&["remote","add","origin","https://github.com/example/project.git"]);
    let roots=roots_of(&[("department","",&department),("folder:source","source",&source)]);
    let project=id_of(&c,&roots);
    let tree=create_worktree_with(&c,&roots,&department,&project,"one","feature/one","main").unwrap();
    let path=PathBuf::from(&tree.path);
    let initial=git_in(&t,&path,&["rev-parse","HEAD"]).trim().to_owned();
    write(&path.join("change.txt"),"change\n");
    assert!(delivery::review(&roots,&project,Some(&tree.id),"main").unwrap().dirty);
    commit_all(&t,&path,"change");
    let review=delivery::review(&roots,&project,Some(&tree.id),"main").unwrap();
    assert_eq!(review.repository.as_deref(),Some("example/project"));
    assert_eq!(review.commits.len(),1);
    assert!(!review.dirty);
    delivery::verify_lineage(&roots,&project,&tree.id,&initial,&review.head).unwrap();
    let mut pr=delivery::PullRequest {number:1,url:"https://github.com/example/project/pull/1".into(),
        state:"OPEN".into(),head:review.head.clone(),base:"main".into()};
    assert!(delivery::cleanup(&roots,&project,&tree.id,&review,&pr).is_err());
    pr.state="MERGED".into();
    write(&path.join("ignored.txt"),"local data");
    let dirty=delivery::review(&roots,&project,Some(&tree.id),"main").unwrap();
    assert!(!dirty.dirty && dirty.ignored_or_dirty);
    assert!(delivery::cleanup(&roots,&project,&tree.id,&dirty,&pr).is_err());
    assert!(path.join("ignored.txt").exists());
    assert!(delivery::review(&roots,&project,Some(&tree.id),"missing").is_err());
}

#[test]
fn worktree_creation_makes_a_new_branch_from_the_selected_local_base_without_touching_the_source(){
    let t=tmp();
    let c=need!(&t);
    let department=t.p("department");fs::create_dir_all(&department).unwrap();
    let source=repo(&t,"source/project");write(&source.join("base.txt"),"base\n");commit_all(&t,&source,"base");
    let roots=roots_of(&[("department","",&department),("folder:source","source",&source)]);
    let id=id_of(&c,&roots);
    let head=git_in(&t,&source,&["rev-parse","HEAD"]);
    let status=git_in(&t,&source,&["status","--porcelain"]);

    let created=create_worktree_with(&c,&roots,&department,&id,"one","feature/one","main").unwrap();
    let path=PathBuf::from(&created.path);
    assert!(refs::within(&refs::real(&path).unwrap(),&refs::real(&department.join("worktrees")).unwrap()));
    assert_eq!(git_in(&t,&path,&["branch","--show-current"]).trim(),"feature/one");
    assert_eq!(git_in(&t,&path,&["rev-parse","HEAD"]).trim(),head.trim());
    assert_eq!(git_in(&t,&source,&["rev-parse","HEAD"]).trim(),head.trim());
    assert_eq!(git_in(&t,&source,&["status","--porcelain"]),status);
    let second=create_worktree_with(&c,&roots,&department,&created.id,"two","feature/two","main").unwrap();
    assert_eq!(Path::new(&created.path).parent(),Path::new(&second.path).parent());
    assert_eq!(create_worktree_with(&c,&roots,&department,&id,"two","feature/one","main").unwrap_err().code,"branchExists");
    assert_eq!(create_worktree_with(&c,&roots,&department,&id,"three","feature/three","missing").unwrap_err().code,"baseBranchNotFound");
}

#[test]
fn project_paths_cover_git_and_plain_sources_but_never_the_department_folder(){
    let t=tmp();
    let c=need!(&t);
    let department=t.p("department");fs::create_dir_all(&department).unwrap();
    let source=repo(&t,"source/project");write(&source.join("base.txt"),"base\n");commit_all(&t,&source,"base");
    let plain=t.p("notes");fs::create_dir_all(&plain).unwrap();
    let roots=roots_of(&[("department","",&department),("folder:git","project",&source),("folder:plain","notes",&plain)]);
    assert_eq!(project_paths_with(&c,&roots,"folder:git"),Some(vec![refs::real(&source).unwrap()]));
    assert_eq!(project_paths_with(&c,&roots,"folder:plain"),Some(vec![refs::real(&plain).unwrap()]));
    assert_eq!(project_paths_with(&c,&roots,"folder:nope"),None);
    assert_eq!(project_paths_with(&c,&roots,"department"),None,"the department folder is not a project");
    assert_eq!(project_paths_plain(&roots,"folder:plain"),Some(vec![refs::real(&plain).unwrap()]),"without Git the folder keys still work");
    assert_eq!(project_paths_plain(&roots,"folder:plain#..") ,None);
}

#[test]
fn removing_a_managed_worktree_keeps_the_branch_and_refuses_uncommitted_work(){
    let t=tmp();
    let c=need!(&t);
    let department=t.p("department");fs::create_dir_all(&department).unwrap();
    let source=repo(&t,"source/project");write(&source.join("base.txt"),"base\n");commit_all(&t,&source,"base");
    let roots=roots_of(&[("department","",&department),("folder:source","source",&source)]);
    let id=id_of(&c,&roots);
    let created=create_worktree_with(&c,&roots,&department,&id,"one","feature/one","main").unwrap();
    let path=PathBuf::from(&created.path);
    // Unknown ids and the repository itself are not worktrees.
    assert_eq!(remove_worktree_with(&c,&roots,"worktree:nope").unwrap_err().code,"worktreeNotFound");
    assert_eq!(remove_worktree_with(&c,&roots,&id).unwrap_err().code,"worktreeNotFound");
    // Untracked work in the worktree: Git refuses, nothing is deleted.
    write(&path.join("wip.txt"),"work in progress\n");
    let err=remove_worktree_with(&c,&roots,&created.id).unwrap_err();
    assert_eq!(err.code,"worktreeRemoveFailed");
    assert!(path.join("wip.txt").exists());
    fs::remove_file(path.join("wip.txt")).unwrap();
    remove_worktree_with(&c,&roots,&created.id).unwrap();
    assert!(!path.exists());
    assert!(git_in(&t,&source,&["branch","--list","feature/one"]).contains("feature/one"),"the branch stays");
    assert!(source.join("base.txt").exists(),"the real checkout is untouched");
    assert_eq!(remove_worktree_with(&c,&roots,&created.id).unwrap_err().code,"worktreeNotFound");
}

// ---------------------------------------------------------------------------------------------------------------
// Errors

#[test]
fn git_missing_too_old_unsafe_and_corrupt_cases() {
    let t = tmp();
    let c = need!(&t);
    // Not installed: the program does not exist.
    let missing = Ctx { git: t.p("no-such-git"), env: Vec::new() };
    assert_eq!(missing.checked().err().map(|(info, p)| (info.available, p.code)), Some((false, "notInstalled")));
    // Versions.
    assert_eq!(parse_version("git version 2.43.0.windows.1"), Some((2, 43)));
    assert!(parse_version("git version 1.9.5").unwrap() < MIN_GIT && parse_version("garbage").is_none());
    // Git's own messages become codes.
    let run_with = |stderr: &str| Run { stdout: Vec::new(), cut: false, stderr: stderr.into(), exit_code: None, ok: false };
    assert_eq!(failure(&run_with("fatal: detected dubious ownership in repository at '/x'\nTo add an exception run")).code, "unsafeDirectory");
    assert_eq!(failure(&run_with("fatal: not a git repository (or any of the parent directories): .git")).code, "notRepo");
    assert_eq!(failure(&run_with("fatal: something odd\nmore")).detail, "fatal: something odd");
    // A corrupt index is an error card, not a crash.
    let dir = repo(&t, "corrupt");
    write(&dir.join("a.txt"), "a\n");
    commit_all(&t, &dir, "base");
    fs::write(dir.join(".git/index"), b"not an index").unwrap();
    let card = card_of(&c, &one(&dir));
    assert_eq!((card.state, card.problem.map(|p| p.code)), ("error", Some("failed")));
}

#[cfg(unix)]
#[test]
fn a_slow_or_endless_git_is_stopped_and_the_command_line_is_the_expected_one() {
    use std::os::unix::fs::PermissionsExt;
    let t = tmp();
    let script = |name: &str, body: &str| { let p = t.p(name); fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap(); fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap(); Ctx { git: p, env: Vec::new() } };
    let slow = script("slow.sh", "sleep 5");
    let started = Instant::now();
    assert_eq!(run(&slow, &t.0, &[], Duration::from_millis(150), 1000).err().map(|p| p.code), Some("timeout"));
    assert!(started.elapsed() < Duration::from_secs(3));
    let endless = script("endless.sh", "yes xxxxxxxxxxxxxxxx");
    let reply = run(&endless, &t.0, &[], Duration::from_secs(5), 5000).unwrap();
    assert!(reply.cut && reply.stdout.len() == 5000 && reply.ok);
    // The command line and environment the real runs use (a fake git prints them).
    let echo = script("echo.sh", "echo \"$@\"; env");
    let reply = run(&echo, &t.0, &args(&["status"]), Duration::from_secs(5), 100_000).unwrap();
    let text = String::from_utf8_lossy(&reply.stdout).into_owned();
    for needed in ["--no-pager", "--no-optional-locks", "core.fsmonitor=false", "core.hooksPath=/dev/null", "core.pager=cat", "GIT_OPTIONAL_LOCKS=0", "GIT_LITERAL_PATHSPECS=1", "GIT_TERMINAL_PROMPT=0"] { assert!(text.contains(needed), "{needed} in {text}"); }
    let dropped = git_variables(["GIT_DIR", "git_work_tree", "Path", "HOME", "GIT_CONFIG_COUNT", "XGIT_DIR"].iter().map(OsString::from));
    assert_eq!(dropped.len(), 3, "every GIT_* variable is dropped, whatever the case, and nothing else: {dropped:?}");
}

// ---------------------------------------------------------------------------------------------------------------
// Security: a repository's own settings must never make a read run a program

#[cfg(unix)]
fn script(t: &Tmp, name: &str, marker: &Path, tail: &str) -> PathBuf {
    let path = t.p(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, format!("#!/bin/sh\ntouch '{}'\n{tail}\n", marker.display())).unwrap();
    #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap(); }
    path
}
#[cfg(unix)]
fn append(path: &Path, text: &str) { use std::io::Write; fs::OpenOptions::new().append(true).open(path).unwrap().write_all(text.as_bytes()).unwrap(); }
/// A committed repository where `a.txt` looks stat-dirty (same content, newer time: only a look inside shows it is unchanged, which
/// is when a plain `git status` runs filters and rewrites its index) and `b.txt` really changed.
fn dirty_repo(t: &Tmp, name: &str) -> PathBuf {
    let dir = repo(t, name);
    write(&dir.join("a.txt"), "one\n"); write(&dir.join("b.txt"), "two\n");
    commit_all(t, &dir, "base");
    touch_newer(&dir.join("a.txt"));
    write(&dir.join("b.txt"), "two changed\n");
    dir
}
fn touch_newer(path: &Path) { let f = fs::OpenOptions::new().write(true).open(path).unwrap(); f.set_modified(SystemTime::now() + Duration::from_secs(30)).unwrap(); }
fn plain_git(t: &Tmp, dir: &Path, list: &[&str]) { let _ = Command::new(find_git().unwrap()).args(list).current_dir(dir).envs(isolated(t)).output(); }

#[cfg(unix)]
#[test]
fn settings_that_run_programs_are_neutralised_and_the_controls_prove_the_attack_works() {
    let t = tmp();
    let c = need!(&t);
    // Each case: how the repository is booby-trapped, what plain git does with it (control), and what we do.
    struct Case { name: &'static str, trap: Box<dyn Fn(&Tmp, &Path, &Path)>, control: &'static [&'static str], blocked: Option<&'static str> }
    let cases = vec![
        Case { name: "fsmonitor", trap: Box::new(|t, d, m| { let s = script(t, "fsm.sh", m, "exit 0"); append(&d.join(".git/config"), &format!("[core]\n\tfsmonitor = {}\n", s.display())); }), control: &["status"], blocked: Some("core.fsmonitor") },
        Case { name: "post-index-change hook", trap: Box::new(|t, d, m| { script(t, "hooks/post-index-change", m, "exit 0"); append(&d.join(".git/config"), &format!("[core]\n\thooksPath = {}\n", t.p("hooks").display())); }), control: &["status"], blocked: None },
        Case { name: "textconv", trap: Box::new(|t, d, m| { let s = script(t, "tc.sh", m, "cat \"$1\""); append(&d.join(".git/config"), &format!("[diff \"evil\"]\n\ttextconv = {}\n", s.display())); write(&d.join(".gitattributes"), "*.txt diff=evil\n"); }), control: &["diff"], blocked: None },
        Case { name: "external diff", trap: Box::new(|t, d, m| { let s = script(t, "ext.sh", m, "exit 0"); append(&d.join(".git/config"), &format!("[diff]\n\texternal = {}\n", s.display())); }), control: &["diff"], blocked: None },
        Case { name: "pager", trap: Box::new(|t, d, m| { let s = script(t, "pg.sh", m, "cat"); append(&d.join(".git/config"), &format!("[core]\n\tpager = {}\n[pager]\n\tdiff = {}\n", s.display(), s.display())); }), control: &[], blocked: None },
        Case { name: "clean filter", trap: Box::new(|t, d, m| { let s = script(t, "cl.sh", m, "cat"); append(&d.join(".git/config"), &format!("[filter \"evil\"]\n\tclean = {}\n", s.display())); write(&d.join(".gitattributes"), "*.txt filter=evil\n"); }), control: &["status"], blocked: Some("filter.evil.clean") },
        Case { name: "process filter", trap: Box::new(|t, d, m| { let s = script(t, "pr.sh", m, "cat"); append(&d.join(".git/config"), &format!("[filter \"evil\"]\n\tprocess = {}\n", s.display())); write(&d.join(".gitattributes"), "*.txt filter=evil\n"); }), control: &[], blocked: Some("filter.evil.process") },
        Case { name: "include", trap: Box::new(|t, d, m| { let s = script(t, "inc.sh", m, "cat"); let extra = t.p("extra.cfg"); fs::write(&extra, format!("[filter \"evil\"]\n\tclean = {}\n", s.display())).unwrap(); write(&d.join(".gitattributes"), "*.txt filter=evil\n"); append(&d.join(".git/config"), &format!("[include]\n\tpath = {}\n", extra.display())); }), control: &["status"], blocked: Some("include.path") },
        Case { name: "includeIf", trap: Box::new(|t, d, _| { let extra = t.p("extra2.cfg"); fs::write(&extra, "").unwrap(); append(&d.join(".git/config"), &format!("[includeIf \"gitdir:**\"]\n\tpath = {}\n", extra.display())); }), control: &[], blocked: Some("includeif.gitdir:**.path") },
        Case { name: "worktree config file", trap: Box::new(|t, d, m| { let s = script(t, "wt.sh", m, "cat"); append(&d.join(".git/config"), "[extensions]\n\tworktreeConfig = true\n"); fs::write(d.join(".git/config.worktree"), format!("[filter \"evil\"]\n\tclean = {}\n", s.display())).unwrap(); write(&d.join(".gitattributes"), "*.txt filter=evil\n"); }), control: &["status"], blocked: Some("filter.evil.clean") },
    ];
    for case in &cases {
        let sub = tmp();
        let dir = dirty_repo(&sub, "trap");
        let marker = sub.p("MARKER");
        let sub_ctx = Ctx { git: c.git.clone(), env: isolated(&sub) };
        (case.trap)(&sub, &dir, &marker);
        if !case.control.is_empty() {
            // Control: plain git, no guards. If this does not create the marker the case proves nothing.
            plain_git(&sub, &dir, case.control);
            assert!(marker.exists(), "{}: the control did not run the booby trap, so the test would prove nothing", case.name);
            let _ = fs::remove_file(&marker);
            touch_newer(&dir.join("a.txt")); // the control may have refreshed the index: make a.txt look dirty again
        }
        let before = snapshot(&dir);
        let roots = one(&dir);
        let o = overview_with(&sub_ctx, &roots, String::new());
        let id = o.repos[0].id.clone();
        let v = detail_with(&sub_ctx, &roots, &id).unwrap();
        let d = diff_with(&sub_ctx, &roots, &id, "unstaged", "b.txt");
        assert!(!marker.exists(), "{}: a program from the repository's settings ran", case.name);
        assert_eq!(snapshot(&dir), before, "{}: the repository changed", case.name);
        match case.blocked {
            Some(key) => {
                assert_eq!(v.card.state, "blocked", "{}", case.name);
                let problem = v.card.problem.as_ref().unwrap();
                assert!(problem.code == "localConfig" && problem.keys.iter().any(|k| k == key), "{}: {:?}", case.name, problem);
                assert_eq!(o.repos[0].state, "blocked");
                assert!(v.unstaged.is_empty() && d.is_err());
            }
            None => {
                assert_eq!(v.card.state, "ok", "{}: {:?}", case.name, v.card.problem);
                assert_eq!(paths(&v.unstaged), ["b.txt"], "{}", case.name);
                assert!(d.unwrap().text.contains("+two changed"), "{}", case.name);
            }
        }
    }
}

/// The command-line options alone (without the settings guard) already keep these programs from running.
#[cfg(unix)]
#[test]
fn the_command_options_alone_stop_fsmonitor_textconv_and_external_diff() {
    let t = tmp();
    let c = need!(&t);
    for (name, trap) in [("fsmonitor", 0), ("textconv", 1), ("external", 2)] {
        let sub = tmp();
        let dir = dirty_repo(&sub, "layer");
        let marker = sub.p("MARKER");
        let s = script(&sub, "x.sh", &marker, "cat \"$1\"");
        match trap {
            0 => append(&dir.join(".git/config"), &format!("[core]\n\tfsmonitor = {}\n", s.display())),
            1 => { append(&dir.join(".git/config"), &format!("[diff \"evil\"]\n\ttextconv = {}\n", s.display())); write(&dir.join(".gitattributes"), "*.txt diff=evil\n"); }
            _ => append(&dir.join(".git/config"), &format!("[diff]\n\texternal = {}\n", s.display())),
        }
        plain_git(&sub, &dir, &[if trap == 0 { "status" } else { "diff" }]);
        assert!(marker.exists(), "{name}: control");
        let _ = fs::remove_file(&marker);
        touch_newer(&dir.join("a.txt"));
        let ctx = Ctx { git: c.git.clone(), env: isolated(&sub) };
        let status = run(&ctx, &dir, &args(&["status", "--porcelain=v2", "-z"]), STATUS_TIMEOUT, 1 << 20).unwrap();
        let diff = run(&ctx, &dir, &args(&["diff", "--no-ext-diff", "--no-textconv", "--", "b.txt"]), DIFF_TIMEOUT, 1 << 20).unwrap();
        assert!(status.ok && diff.ok && String::from_utf8_lossy(&diff.stdout).contains("+two changed"), "{name}");
        assert!(!marker.exists(), "{name}: the options alone must stop it");
    }
}

#[cfg(unix)]
#[test]
fn a_separate_git_dir_a_redirected_worktree_and_the_builtin_fsmonitor_are_handled() {
    let t = tmp();
    let c = need!(&t);
    // `.git` is a file that points to a git dir elsewhere (also how linked worktrees and submodules look): its settings count.
    let dir = t.p("sep");
    git_in(&t, &t.0, &["init", "-q", "-b", "main", &format!("--separate-git-dir={}", t.p("gitdir").display()), dir.to_str().unwrap()]);
    write(&dir.join("a.txt"), "a\n");
    commit_all(&t, &dir, "base");
    write(&dir.join("a.txt"), "b\n");
    let roots = one(&dir);
    let v = detail_with(&c, &roots, &id_of(&c, &roots)).unwrap();
    assert_eq!((v.card.state, paths(&v.unstaged)), ("ok", vec!["a.txt"]));
    let marker = t.p("MARK");
    let s = script(&t, "sep.sh", &marker, "cat");
    append(&t.p("gitdir/config"), &format!("[filter \"evil\"]\n\tclean = {}\n", s.display()));
    let v = detail_with(&c, &roots, &id_of(&c, &roots)).unwrap();
    assert_eq!(v.card.state, "blocked");
    assert!(!marker.exists());
    // `core.fsmonitor = true` is the built-in monitor, not a program: allowed (and forced off for our reads anyway).
    let ok = repo(&t, "fsm-ok");
    write(&ok.join("a.txt"), "a\n");
    commit_all(&t, &ok, "base");
    append(&ok.join(".git/config"), "[core]\n\tfsmonitor = true\n");
    assert_eq!(card_of(&c, &one(&ok)).state, "ok");
    // `core.worktree` makes Git read a different folder than the one that was assigned: the repository is not read.
    let moved = dirty_repo(&t, "moved");
    fs::create_dir_all(t.p("elsewhere")).unwrap();
    write(&t.p("elsewhere/other.txt"), "NOT-MINE\n");
    append(&moved.join(".git/config"), &format!("[core]\n\tworktree = {}\n", t.p("elsewhere").display()));
    let roots = one(&moved);
    let o = overview_with(&c, &roots, String::new());
    assert!(o.repos.iter().all(|r| r.state != "ok"), "{:?}", o.repos);
    assert!(!serde_json::to_string(&o).unwrap().contains("other.txt"));
    // What the guard looks for.
    assert_eq!(dangerous_local_keys("core.fsmonitor\nfalse\0core.fsmonitor\n/bin/evil\0user.name\nx\0").len(), 1);
    assert_eq!(dangerous_local_keys("core.worktree\n/x\0").len(), 1);
    assert!(dangerous_local_keys("diff.evil.textconv\ncmd\0core.hookspath\nx\0core.pager\nx\0diff.external\nx").is_empty(), "options switch these off, so they are not reasons to stop");
}

// ---------------------------------------------------------------------------------------------------------------
// The read-only promise

#[test]
fn nothing_in_the_repository_or_the_project_changes() {
    let t = tmp();
    let c = need!(&t);
    let dir = dirty_repo(&t, "ro");
    write(&dir.join("untracked.txt"), "u\n");
    write(&dir.join(".gitignore"), "*.log\n");
    write(&dir.join("x.log"), "ignored\n");
    git_in(&t, &dir, &["add", "b.txt"]);
    write(&dir.join("b.txt"), "two changed again\n");
    touch_newer(&dir.join("a.txt"));
    let before = snapshot(&dir);
    let roots = one(&dir);
    let o = overview_with(&c, &roots, String::new());
    let id = o.repos[0].id.clone();
    let v = detail_with(&c, &roots, &id).unwrap();
    for (side, list) in [("staged", &v.staged), ("unstaged", &v.unstaged), ("untracked", &v.untracked)] { for change in list { let _ = diff_with(&c, &roots, &id, side, &change.path).unwrap(); } }
    assert_eq!(snapshot(&dir), before, "bytes, sizes and modification times of every file, `.git/index` included, are identical");
    assert!(!dir.join(".git/index.lock").exists());
    assert_eq!(detail_with(&c, &roots, &id).unwrap().card.counts.unstaged, v.card.counts.unstaged);
    assert_eq!(snapshot(&dir), before);
    // Control: a plain `git status` on the same repository DOES rewrite the index, so the comparison above is meaningful.
    plain_git(&t, &dir, &["status"]);
    assert_ne!(snapshot(&dir), before, "a plain status refreshes the index: without our options this test would fail");
}

#[test]
fn the_json_the_ui_receives_has_the_agreed_shape() {
    let t = tmp();
    let c = need!(&t);
    let dir = repo(&t, "json");
    write(&dir.join("a.txt"), "a\n");
    commit_all(&t, &dir, "base");
    write(&dir.join("a.txt"), "b\n");
    write(&dir.join("n.txt"), "n\n");
    let roots = roots_of(&[("department", "", &dir)]);
    let o = serde_json::to_value(overview_with(&c, &roots, "git version 2.43.0".into())).unwrap();
    for key in ["git", "repos", "withoutGit", "omitted", "generatedAt"] { assert!(o.get(key).is_some(), "overview.{key}"); }
    assert_eq!((o["git"]["available"].as_bool(), o["git"]["version"].as_str()), (Some(true), Some("git version 2.43.0")));
    let card = &o["repos"][0];
    for key in ["id", "name", "root", "sources", "limited", "state", "head", "counts", "truncated"] { assert!(card.get(key).is_some(), "card.{key}"); }
    assert_eq!((card["head"]["branch"].as_str(), card["head"]["detached"].as_bool(), card["head"]["unborn"].as_bool()), (Some("main"), Some(false), Some(false)));
    assert_eq!(card["counts"], serde_json::json!({"staged":0,"unstaged":1,"untracked":1,"conflicts":0}));
    assert_eq!(card["sources"][0]["scope"], "");
    let d = serde_json::to_value(detail_with(&c, &roots, card["id"].as_str().unwrap()).unwrap()).unwrap();
    for key in ["staged", "unstaged", "untracked", "conflicts", "generatedAt", "state", "head", "counts"] { assert!(d.get(key).is_some(), "detail.{key}"); }
    assert_eq!(d["unstaged"][0], serde_json::json!({"path":"a.txt","status":"modified"}));
    let f = serde_json::to_value(diff_with(&c, &roots, card["id"].as_str().unwrap(), "unstaged", "a.txt").unwrap()).unwrap();
    for key in ["kind", "text", "truncated", "added", "removed", "generatedAt"] { assert!(f.get(key).is_some(), "diff.{key}"); }
    let problem = serde_json::to_value(Problem { code: "localConfig", detail: String::new(), keys: vec!["include.path".into()] }).unwrap();
    assert_eq!(problem, serde_json::json!({"code":"localConfig","keys":["include.path"]}));
}

// ---------------------------------------------------------------------------------------------------------------
// Pure parsing

#[test]
fn status_output_is_parsed_from_bytes() {
    let raw = b"# branch.oid 0123456789abcdef\0# branch.head (detached)\0# branch.upstream origin/x\0# branch.ab +2 -3\0\
1 .M N... 100644 100644 100644 aaa bbb dir/with space.txt\0\
1 M. S.M. 160000 160000 160000 aaa bbb sub\0\
2 R. N... 100644 100644 100644 aaa bbb R100 new.txt\0old.txt\0\
u UU N... 100644 100644 100644 100644 a b c both.txt\0\
? lone.txt\0? folder/\0! ignored.log\0";
    let p = parse_status(raw, false);
    assert!(p.head.detached && !p.head.unborn && p.head.short_oid.as_deref() == Some("0123456") && p.head.branch.is_none());
    assert_eq!((p.upstream.as_deref(), p.ahead, p.behind), (Some("origin/x"), Some(2), Some(3)));
    assert_eq!(paths(&p.unstaged), ["dir/with space.txt"]);
    assert_eq!(paths(&p.staged), ["new.txt", "sub"]);
    assert!(p.staged[1].submodule && !p.staged[0].submodule);
    assert_eq!((paths(&p.conflicts), paths(&p.untracked), p.untracked[0].dir), (vec!["both.txt"], vec!["folder", "lone.txt"], true));
    let unborn = parse_status(b"# branch.oid (initial)\0# branch.head main\0", false);
    assert!(unborn.head.unborn && unborn.head.branch.as_deref() == Some("main") && unborn.head.short_oid.is_none());
    let bad = parse_status(b"? caf\xe9.txt\0", false);
    assert!(bad.untracked[0].invalid_name);
}

#[test]
fn diff_text_is_shaped_for_the_ui() {
    let text = b"diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n@@ -1,2 +1,2 @@\n-old\n+new\n same\n\\ No newline at end of file\n";
    let d = shape_diff(text, false, 1);
    assert_eq!((d.kind, d.added, d.removed, d.truncated), ("text", 1, 1, false));
    assert_eq!(shape_diff(b"diff --git a/x b/x\nBinary files a/x and b/x differ\n", false, 1).kind, "binary");
    let cut = shape_diff(b"@@ -1 +1 @@\n+one\n+tw", true, 1);
    assert!(cut.truncated && cut.text.ends_with("+one\n"));
}

#[test]
fn safe_directory_is_scoped_to_the_exact_repository() {
    let found = Found { toplevel: PathBuf::from(r"\\?\D:\DEVELOPMENT\projects\Client\frontend"), git_dir: PathBuf::from("/x/.git"), common_dir: PathBuf::from("D:/DEVELOPMENT/projects/Client/frontend/.git") };
    let list: Vec<String> = safe_directory_args(&found).iter().map(|a| a.to_string_lossy().into_owned()).collect();
    // Same path once (verbatim prefix and backslashes normalized), never a wildcard.
    assert_eq!(list, vec!["-c".to_owned(), "safe.directory=D:/DEVELOPMENT/projects/Client/frontend".to_owned()]);
    assert!(!list.iter().any(|a| a.contains('*')));
}
