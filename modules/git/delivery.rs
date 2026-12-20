use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all="camelCase")]
pub(crate) struct Review {
    pub branch: String,
    pub head: String,
    pub base: String,
    pub base_oid: String,
    pub commits: Vec<String>,
    pub changes: String,
    pub dirty: bool,
    pub ignored_or_dirty: bool,
    pub repository: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct PullRequest {
    pub number: u64,
    pub url: String,
    pub state: String,
    #[serde(rename="headRefOid")] pub head: String,
    #[serde(rename="baseRefName")] pub base: String,
}

fn checked(ctx:&Ctx, cwd:&Path, argv:&[&str], timeout:Duration) -> Result<String,Problem> {
    let result=run(ctx,cwd,&args(argv),timeout,512*1024)?;
    if !result.ok || result.cut { return Err(Problem::new("deliveryGitFailed")); }
    Ok(String::from_utf8_lossy(&result.stdout).trim_end().to_owned())
}

fn oid(s:&str)->bool { matches!(s.len(),40|64) && s.bytes().all(|c|c.is_ascii_hexdigit()) }

fn github_repo(url:&str)->Option<String> {
    let path=url.strip_prefix("https://github.com/")?;
    let path=path.strip_suffix(".git").unwrap_or(path);
    let mut parts=path.split('/');
    let owner=parts.next()?;
    let repo=parts.next()?;
    let valid=|s:&str| !s.is_empty() && s!="." && s!=".." && s.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'-'|b'_'|b'.'));
    if parts.next().is_some() || !valid(owner) || !valid(repo) { return None; }
    Some(format!("{owner}/{repo}"))
}

// Publishing can run credential helpers. Reject repository-controlled commands and URL rewrites.
fn publication_config(ctx:&Ctx, path:&Path)->Result<(),Problem> {
    let config=checked(ctx,path,&["config","--local","--list","-z","--no-includes"],QUICK_TIMEOUT)?;
    let allowed=|key:&str| {
        matches!(key,"core.repositoryformatversion"|"core.filemode"|"core.bare"|"core.logallrefupdates"|
            "core.ignorecase"|"core.precomposeunicode"|"core.symlinks"|"core.autocrlf"|"core.safecrlf"|
            "extensions.worktreeconfig"|"remote.origin.url"|"remote.origin.fetch"|"init.defaultbranch")
            || key.starts_with("user.")
            || (key.starts_with("branch.") && (key.ends_with(".remote")||key.ends_with(".merge")))
    };
    if config.split('\0').filter(|v|!v.is_empty()).any(|v|!allowed(&v.split('\n').next().unwrap_or("").to_ascii_lowercase())) {
        return Err(Problem::new("deliveryUnsafeConfig"));
    }
    if let Some(found)=discover(ctx,path)? {
        if found.git_dir.join("config.worktree").exists() { return Err(Problem::new("deliveryUnsafeConfig")); }
    }
    Ok(())
}

pub(crate) fn review(roots:&[Root], project:&str, tree:Option<&str>, base:&str)->Result<Review,Problem> {
    let (ctx,_)=Ctx::system().map_err(|(_,p)|p)?;
    let location=task_location_with(&ctx,roots,project,tree)?;
    let path=PathBuf::from(&location.worktree_path);
    let branch=location.branch.ok_or_else(||Problem::new("deliveryDetached"))?;
    let head=location.base_commit.filter(|s|oid(s)).ok_or_else(||Problem::new("deliveryDetached"))?;
    if base.is_empty() || base.len()>240 || base.starts_with('-') ||
        checked(&ctx,&path,&["check-ref-format",&format!("refs/heads/{base}")],QUICK_TIMEOUT).is_err() {
        return Err(Problem::new("deliveryBase"));
    }
    let base_ref=format!("refs/heads/{base}");
    let base_oid=checked(&ctx,&path,&["rev-parse","--verify",&base_ref],QUICK_TIMEOUT)?;
    if !oid(&base_oid) { return Err(Problem::new("deliveryBase")); }
    let range=format!("{base_oid}..{head}");
    let log=checked(&ctx,&path,&["log","--format=%H%x09%s","-n","101",&range,"--"],STATUS_TIMEOUT)?;
    let commits=log.lines().map(str::to_owned).collect::<Vec<_>>();
    if commits.len()>100 { return Err(Problem::new("deliveryTooManyCommits")); }
    let changes=checked(&ctx,&path,&["diff","--stat","--no-ext-diff","--no-textconv",&base_oid,&head,"--"],DIFF_TIMEOUT)?;
    let dirty=!checked(&ctx,&path,&["status","--porcelain=v1","--untracked-files=all","--ignore-submodules=none"],STATUS_TIMEOUT)?.is_empty();
    let ignored_or_dirty=!checked(&ctx,&path,&["status","--porcelain=v1","--untracked-files=all","--ignored","--ignore-submodules=none"],STATUS_TIMEOUT)?.is_empty();
    let repository=if publication_config(&ctx,&path).is_ok() {
        checked(&ctx,&path,&["remote","get-url","--push","--all","origin"],QUICK_TIMEOUT).ok().and_then(|s|github_repo(&s))
    } else { None };
    Ok(Review {branch,head,base:base.into(),base_oid,commits,changes,dirty,ignored_or_dirty,repository})
}

fn gh_path()->Result<PathBuf,Problem> {
    let dirs:Vec<_>=std::env::var_os("PATH").map(|p|std::env::split_paths(&p).filter(|p|p.is_absolute()).collect()).unwrap_or_default();
    super::super::file_explorer::find_in_dirs(&dirs,if cfg!(windows){&["gh.exe"]}else{&["gh"]}).ok_or_else(||Problem::new("deliveryGhMissing"))
}

fn gh(argv:&[&str])->Result<String,Problem> {
    let mut command=Command::new(gh_path()?);
    command.args(argv).env("GH_HOST","github.com").env_remove("GH_REPO").env("GH_PROMPT_DISABLED","1").env("GH_NO_UPDATE_NOTIFIER","1")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; command.creation_flags(0x0800_0000); }
    let result=execute_command(command,WORKTREE_TIMEOUT,512*1024)?;
    if !result.ok || result.cut { return Err(Problem::new("deliveryGithubFailed")); }
    Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
}

pub(crate) fn pull_request(repo:&str, branch:&str)->Result<Option<PullRequest>,Problem> {
    if github_repo(&format!("https://github.com/{repo}")).is_none() {return Err(Problem::new("deliveryRemote"))}
    let owner=repo.split('/').next().unwrap_or("");
    let head=format!("head={owner}:{branch}");
    let endpoint=format!("repos/{repo}/pulls");
    let raw=gh(&["api",&endpoint,"--method","GET","-f",&head,"-f","state=all","-f","per_page=100"])?;
    let rows:Vec<serde_json::Value>=serde_json::from_str(&raw).map_err(|_|Problem::new("deliveryGithubFailed"))?;
    // GitHub's REST response uses nested head and base objects.
    for row in rows {
        if row["head"]["ref"].as_str()!=Some(branch) || !row["head"]["repo"]["full_name"].as_str().is_some_and(|s|s.eq_ignore_ascii_case(repo)) { continue; }
        let state=if !row["merged_at"].is_null() {"MERGED".to_owned()}else{row["state"].as_str().unwrap_or("").to_uppercase()};
        let pr=PullRequest {number:row["number"].as_u64().ok_or_else(||Problem::new("deliveryGithubFailed"))?,
            url:row["html_url"].as_str().filter(|s|s.starts_with(&format!("https://github.com/{repo}/pull/"))).ok_or_else(||Problem::new("deliveryGithubFailed"))?.into(),
            state,head:row["head"]["sha"].as_str().unwrap_or("").into(),base:row["base"]["ref"].as_str().unwrap_or("").into()};
        return Ok(Some(pr));
    }
    Ok(None)
}

pub(crate) fn verify_lineage(roots:&[Root],project:&str,tree:&str,initial:&str,head:&str)->Result<(),Problem> {
    if !oid(initial) || !oid(head) {return Err(Problem::new("deliveryLineage"))}
    let (ctx,_)=Ctx::system().map_err(|(_,p)|p)?;
    let location=task_location_with(&ctx,roots,project,Some(tree))?;
    let result=run(&ctx,Path::new(&location.worktree_path),&args(&["merge-base","--is-ancestor",initial,head]),QUICK_TIMEOUT,4096)?;
    if !result.ok || result.cut {return Err(Problem::new("deliveryLineage"))}
    Ok(())
}

pub(crate) fn publish(roots:&[Root],project:&str,tree:&str,expected:&Review)->Result<(),Problem> {
    let current=review(roots,project,Some(tree),&expected.base)?;
    if current!=*expected || current.dirty || current.commits.is_empty() || current.repository.is_none() {
        return Err(Problem::new("deliveryChanged"));
    }
    let (ctx,_)=Ctx::system().map_err(|(_,p)|p)?;
    let location=task_location_with(&ctx,roots,project,Some(tree))?;
    let managed=managed_worktree_path_with(&ctx,roots,tree)?.ok_or_else(||Problem::new("worktreeNotFound"))?;
    if refs::real(&managed).ok()!=refs::real(Path::new(&location.worktree_path)).ok() {return Err(Problem::new("worktreeNotFound"))}
    let path=Path::new(&location.worktree_path);
    publication_config(&ctx,path)?;
    let reference=format!("refs/heads/{}",current.branch);
    let url=format!("https://github.com/{}.git",current.repository.as_ref().unwrap());
    let base_ref=format!("refs/heads/{}",current.base);
    let remote_base=checked(&ctx,path,&["-c","protocol.allow=never","-c","protocol.https.allow=always","ls-remote","--heads",&url,&base_ref],WORKTREE_TIMEOUT)?;
    if remote_base.split_whitespace().next()!=Some(current.base_oid.as_str()) {return Err(Problem::new("deliveryBaseChanged"))}
    let remote=checked(&ctx,path,&["-c","protocol.allow=never","-c","protocol.https.allow=always","ls-remote","--heads",&url,&reference],WORKTREE_TIMEOUT)?;
    if !remote.is_empty() {
        if remote.split_whitespace().next()==Some(current.head.as_str()) {return Ok(())}
        return Err(Problem::new("deliveryRemoteConflict"));
    }
    let spec=format!("{}:{reference}",current.head);
    checked(&ctx,path,&["-c","protocol.allow=never","-c","protocol.https.allow=always","-c","push.gpgSign=false",
        "push","--no-verify","--no-follow-tags","--recurse-submodules=no","origin",&spec],WORKTREE_TIMEOUT)?;
    Ok(())
}

pub(crate) fn create_pr(repo:&str,branch:&str,base:&str,title:&str,body:&str)->Result<(),Problem> {
    if github_repo(&format!("https://github.com/{repo}")).is_none() || title.trim().is_empty() || title.len()>200 {
        return Err(Problem::new("deliveryInvalid"));
    }
    gh(&["pr","create","--draft","--repo",repo,"--head",branch,"--base",base,"--title",title,
        "--body",body])?;
    Ok(())
}

pub(crate) fn cleanup(roots:&[Root],project:&str,tree:&str,expected:&Review,pr:&PullRequest)->Result<(),Problem> {
    let current=review(roots,project,Some(tree),&expected.base)?;
    if current!=*expected || current.ignored_or_dirty || pr.state!="MERGED" || pr.head!=current.head ||
        current.repository.is_none() {return Err(Problem::new("deliveryCleanupUnsafe"))}
    let (ctx,_)=Ctx::system().map_err(|(_,p)|p)?;
    if managed_worktree_path_with(&ctx,roots,tree)?.is_none() {return Err(Problem::new("worktreeNotFound"))}
    let live=pull_request(current.repository.as_deref().unwrap(),&current.branch)?.ok_or_else(||Problem::new("deliveryCleanupUnsafe"))?;
    if live.number!=pr.number || live.state!="MERGED" || live.head!=current.head {return Err(Problem::new("deliveryCleanupUnsafe"))}
    remove_worktree(roots,tree)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_plain_github_https_remotes_are_publishable() {
        assert_eq!(github_repo("https://github.com/owner/repo.git").as_deref(),Some("owner/repo"));
        for url in ["https://github.com.evil/owner/repo","https://user@github.com/o/r","https://github.com/o/r?x","git@github.com:o/r","https://github.com/o/../r"] {
            assert!(github_repo(url).is_none());
        }
    }
}
