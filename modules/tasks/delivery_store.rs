//! Task delivery journal. External operations are explicit and recoverable through a fresh review.
use super::{chat_refs,chat_storage,chat_steering,flow_store,git_review};
use rusqlite::{Connection,OptionalExtension,params};
use serde::Deserialize;
use serde_json::{json,Value};
use std::sync::{Arc,Mutex,OnceLock,Weak};
use std::collections::HashMap;
use git_review::delivery::{Review,PullRequest};

// Serialize operations on a shared checkout while allowing independent tasks to proceed.
fn operation_lock(flow:&str)->Arc<Mutex<()>> {
    static LOCKS:OnceLock<Mutex<HashMap<String,Weak<Mutex<()>>>>> = OnceLock::new();
    let mut locks=LOCKS.get_or_init(Default::default).lock().unwrap_or_else(|e|e.into_inner());
    locks.retain(|_,v|v.strong_count()>0);
    if let Some(lock)=locks.get(flow).and_then(Weak::upgrade) {return lock}
    let lock=Arc::new(Mutex::new(()));
    locks.insert(flow.into(),Arc::downgrade(&lock));
    lock
}

pub(super) fn ensure(db:&Connection)->std::io::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS task_delivery_events (
        id TEXT PRIMARY KEY, flow_id TEXT NOT NULL REFERENCES flows(id) ON DELETE CASCADE,
        action TEXT NOT NULL, phase TEXT NOT NULL, status TEXT NOT NULL,
        payload TEXT, created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
        updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
    ); CREATE INDEX IF NOT EXISTS delivery_by_flow ON task_delivery_events(flow_id,created_at);")
        .map_err(std::io::Error::other)
}

pub(super) fn recover(db:&Connection)->std::io::Result<()> {
    db.execute("UPDATE task_delivery_events SET status='interrupted',updated_at=CURRENT_TIMESTAMP WHERE status='running'",[])
        .map_err(std::io::Error::other)?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(super) struct Request {
    pub action:String,
    pub base:String,
    pub review:Option<Review>,
    pub title:Option<String>,
    pub body:Option<String>,
}

fn err(code:&str)->String {code.to_owned()}
fn db_error(_:rusqlite::Error)->String {err("delivery.disk")}
fn problem(p:git_review::Problem)->String {format!("delivery.{}",p.code)}

struct Task {
    flow:String, department:String, project:String, tree:Option<String>, status:String, created:String, updated:String,
    branch:Option<String>, initial:Option<String>, path:Option<String>,
}
fn task(db:&Connection,department:&str,id:&str)->Result<Task,String> {
    let row:Option<(String,String,String,String,String)>=db.query_row(
        "SELECT id,status,created_at,updated_at,department_id FROM flows WHERE department_id=?1 AND (id=?2 OR plan_id=?2)",
        params![department,id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional().map_err(db_error)?;
    let (flow,status,created,updated,department)=row.ok_or_else(||err("delivery.taskMissing"))?;
    let context=flow_store::git_context_in(db,&flow).map_err(|_|err("delivery.disk"))?.ok_or_else(||err("delivery.noContext"))?;
    let project=context.project_id.ok_or_else(||err("delivery.noContext"))?;
    let location=context.location;
    Ok(Task {flow,department,project,tree:context.worktree_id,status,created,updated,
        branch:location.as_ref().and_then(|l|l.branch.clone()),
        initial:location.as_ref().and_then(|l|l.base_commit.clone()),
        path:location.map(|l|l.worktree_path)})
}

fn checkout_in_use(db:&Connection,tree:&str)->Result<bool,String> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM app_state WHERE key LIKE 'active_worktree:%' AND value=?1)
        OR EXISTS(SELECT 1 FROM flow_git_context g JOIN flows f ON f.id=g.flow_id
          WHERE json_extract(g.snapshot,'$.worktreeId')=?1 AND f.status IN ('running','failed','interrupted'))",
        [tree],|r|r.get(0)).map_err(db_error)
}

fn event(db:&Connection,flow:&str,action:&str,review:&Review)->Result<String,String> {
    let id=uuid::Uuid::new_v4().to_string();
    db.execute("INSERT INTO task_delivery_events(id,flow_id,action,phase,status,payload,created_at,updated_at) VALUES(?1,?2,?3,'review','running',?4,strftime('%Y-%m-%d %H:%M:%f','now'),strftime('%Y-%m-%d %H:%M:%f','now'))",
        params![id,flow,action,serde_json::to_string(&json!({"review":review})).map_err(|_|err("delivery.disk"))?]).map_err(db_error)?;
    Ok(id)
}
fn phase(db:&Connection,id:&str,phase:&str,status:&str,review:&Review,pr:Option<&PullRequest>)->Result<(),String> {
    db.execute("UPDATE task_delivery_events SET phase=?2,status=?3,payload=?4,updated_at=strftime('%Y-%m-%d %H:%M:%f','now') WHERE id=?1",
        params![id,phase,status,serde_json::to_string(&json!({"review":review,"pr":pr})).map_err(|_|err("delivery.disk"))?]).map_err(db_error)?;
    Ok(())
}

fn history(db:&Connection,t:&Task)->Result<Value,String> {
    let mut q=db.prepare("SELECT action,phase,status,payload,created_at FROM task_delivery_events WHERE flow_id=?1 ORDER BY rowid DESC LIMIT 100").map_err(db_error)?;
    let rows=q.query_map([&t.flow],|r| {
        let payload:Option<String>=r.get(3)?;
        Ok(json!({"action":r.get::<_,String>(0)?,"phase":r.get::<_,String>(1)?,"status":r.get::<_,String>(2)?,
            "payload":payload.and_then(|s|serde_json::from_str::<Value>(&s).ok()),"at":r.get::<_,String>(4)?}))
    }).map_err(db_error)?.collect::<rusqlite::Result<Vec<_>>>().map_err(db_error)?;
    let (approvals,queries,errors,retries,seconds,execution_ms):(i64,i64,i64,i64,Option<f64>,Option<i64>)=db.query_row(
        "SELECT coalesce(sum(action IN ('publish','cleanup')),0),coalesce(sum(action='refresh'),0),
         coalesce(sum(status IN ('failed','interrupted')),0),
         coalesce(sum(EXISTS(SELECT 1 FROM task_delivery_events prev WHERE prev.flow_id=e.flow_id AND prev.action=e.action AND prev.rowid<e.rowid AND prev.status IN ('failed','interrupted') AND NOT EXISTS(SELECT 1 FROM task_delivery_events newer WHERE newer.flow_id=e.flow_id AND newer.action=e.action AND newer.rowid>prev.rowid AND newer.rowid<e.rowid))),0),
         (SELECT (julianday(min(updated_at))-julianday(?2))*86400 FROM task_delivery_events WHERE flow_id=?1 AND action='publish' AND status='done'),
         sum(CASE WHEN status IN ('done','failed') THEN cast(max(0,round((julianday(updated_at)-julianday(created_at))*86400000)) AS INTEGER) END)
         FROM task_delivery_events e WHERE flow_id=?1",params![t.flow,t.created],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).map_err(db_error)?;
    let commands=super::command_store::audit_metrics(db,&t.department,&t.flow).map_err(|_|err("delivery.disk"))?;
    let command_retries:i64=db.query_row("SELECT coalesce(sum(max(attempts-1,0)),0) FROM flow_steps WHERE flow_id=?1",[&t.flow],|r|r.get(0)).map_err(db_error)?;
    let elapsed:Option<f64>=db.query_row("SELECT (julianday(?2)-julianday(?1))*86400",params![t.created,t.updated],|r|r.get(0)).map_err(db_error)?;
    let human=approvals+commands["approvals"].as_i64().unwrap_or(0)+commands["rejections"].as_i64().unwrap_or(0);
    Ok(json!({"events":rows,"interventions":human,"deliveryApprovals":approvals,"deliveryQueries":queries,
        "deliveryErrors":errors,"deliveryRetries":retries,"deliveryExecutionMs":execution_ms,
        "stepRetries":command_retries,"commands":commands,"deliverySeconds":seconds.map(|v|v.max(0.0).round() as i64),
        "taskSeconds":if t.status=="done" {elapsed.map(|v|v.max(0.0).round() as i64)}else{None}}))
}

trait Publisher {
    fn lookup(&self)->Result<Option<PullRequest>,String>;
    fn push(&self)->Result<(),String>;
    fn create(&self)->Result<(),String>;
}

struct Github<'a> {
    roots:&'a [chat_refs::Root], project:&'a str, tree:&'a str, review:&'a Review,
    repo:&'a str, title:&'a str, body:&'a str,
}
impl Publisher for Github<'_> {
    fn lookup(&self)->Result<Option<PullRequest>,String> {
        git_review::delivery::pull_request(self.repo,&self.review.branch).map_err(problem)
    }
    fn push(&self)->Result<(),String> {
        git_review::delivery::publish(self.roots,self.project,self.tree,self.review).map_err(problem)
    }
    fn create(&self)->Result<(),String> {
        git_review::delivery::create_pr(self.repo,&self.review.branch,&self.review.base,self.title,self.body).map_err(problem)
    }
}

// A retry first looks for the PR. The Git push also checks the remote head before sending.
fn publish_with(remote:&impl Publisher,review:&Review,mut mark:impl FnMut(&'static str)->Result<(),String>)->Result<PullRequest,String> {
    if let Some(pr)=remote.lookup()? {
        if pr.state!="OPEN" || pr.head!=review.head || pr.base!=review.base {return Err(err("delivery.prConflict"))}
        return Ok(pr)
    }
    mark("push")?;
    remote.push()?;
    mark("createPr")?;
    remote.create()?;
    let pr=remote.lookup()?.ok_or_else(||err("delivery.prUnconfirmed"))?;
    if pr.state!="OPEN" || pr.head!=review.head || pr.base!=review.base {return Err(err("delivery.prConflict"))}
    Ok(pr)
}

pub(super) fn run(department:&str,id:&str,request:Request)->Result<Value,String> {
    let db=chat_storage::open().map_err(|_|err("delivery.disk"))?;
    let t=task(&db,department,id)?;
    let lock_key=t.tree.as_ref().map(|tree|format!("tree:{tree}")).unwrap_or_else(||format!("flow:{}",t.flow));
    let lock=operation_lock(&lock_key);
    let _guard=lock.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=history(&db,&t)?;
    let last=h["events"].as_array().and_then(|a|a.first()).cloned();
    let removed=last.as_ref().is_some_and(|v|v["action"]=="cleanup" && v["status"]=="done");
    if removed {
        if request.action!="view" {return Err(err("delivery.removed"))}
        return Ok(json!({"review":null,"pr":last.as_ref().and_then(|v|v["payload"].get("pr")),"removed":true,"history":h}));
    }
    let roots=chat_refs::department_roots(department).map_err(|_|err("delivery.roots"))?;
    // A crash after Git removed the checkout can leave the journal in the remove phase.
    // Recover only when the recorded checkout is absent and a merged PR was recorded.
    if let Some(last)=&last {
        if last["action"]=="cleanup" && last["phase"]=="remove" && (last["status"]=="interrupted" || last["status"]=="running")
            && last["payload"]["pr"]["state"]=="MERGED" {
            if let (Some(tree),Some(path))=(t.tree.as_deref(),t.path.as_deref()) {
                if std::fs::symlink_metadata(path).is_err_and(|e|e.kind()==std::io::ErrorKind::NotFound)
                    && git_review::managed_worktree_path(&roots,tree).map_err(problem)?.is_none() {
                    db.execute("UPDATE task_delivery_events SET status='done',updated_at=CURRENT_TIMESTAMP
                        WHERE flow_id=?1 AND rowid=(SELECT max(rowid) FROM task_delivery_events WHERE flow_id=?1)",[&t.flow]).map_err(db_error)?;
                    h=history(&db,&t)?;
                    if request.action!="view" {return Err(err("delivery.removed"))}
                    return Ok(json!({"review":null,"pr":last["payload"]["pr"],"removed":true,"history":h,"managed":true}));
                }
            }
        }
    }
    let review=git_review::delivery::review(&roots,&t.project,t.tree.as_deref(),&request.base).map_err(problem)?;
    if t.branch.as_ref()!=Some(&review.branch) {return Err(err("delivery.branchChanged"))}
    let commands=super::command_runner::persisted_list(department).map_err(|_|err("delivery.disk"))?
        .into_iter().filter(|r|r.flow_id.as_deref()==Some(&t.flow))
        .map(|r|json!({"command":r.command,"status":r.status,"exitCode":r.result.and_then(|v|v.exit_code)})).collect::<Vec<_>>();
    let repo=review.repository.as_deref();
    let mut pr=h["events"].as_array().into_iter().flatten()
        .find(|v|v["status"]=="done" || v["phase"]=="remove")
        .and_then(|v|serde_json::from_value::<PullRequest>(v["payload"]["pr"].clone()).ok());
    if request.action=="view" {return Ok(json!({"review":review,"pr":pr,"removed":false,"history":h,"commands":commands,"managed":t.tree.is_some()}))}
    if t.status!="done" {return Err(err("delivery.taskRunning"))}
    if !matches!(request.action.as_str(),"refresh"|"publish"|"cleanup") {return Err(err("delivery.invalid"))}
    if request.action!="refresh" && request.review.as_ref()!=Some(&review) {return Err(err("delivery.changed"))}
    let repo=repo.ok_or_else(||err("delivery.remote"))?;
    let event_id=event(&db,&t.flow,&request.action,&review)?;
    let mut step="review";
    let result=(||->Result<(),String>{
        match request.action.as_str() {
            "refresh"=>{pr=git_review::delivery::pull_request(repo,&review.branch).map_err(problem)?;},
            "publish"=>{
                let tree=t.tree.as_deref().ok_or_else(||err("delivery.managedRequired"))?;
                let title=request.title.as_deref().unwrap_or("").trim();
                let body=request.body.as_deref().unwrap_or("");
                if body.len()>8000 || body.chars().any(|c|c.is_control() && c!='\n' && c!='\t') {return Err(err("delivery.body"))}
                if title.is_empty() || title.len()>200 || title.chars().any(char::is_control) {return Err(err("delivery.title"))}
                if review.dirty || review.commits.is_empty() {return Err(err("delivery.commitRequired"))}
                let initial=t.initial.as_deref().ok_or_else(||err("delivery.noContext"))?;
                git_review::delivery::verify_lineage(&roots,&t.project,tree,initial,&review.head).map_err(problem)?;
                let remote=Github {roots:&roots,project:&t.project,tree,review:&review,repo,title,body};
                pr=Some(publish_with(&remote,&review,|next| {
                    step=next;
                    phase(&db,&event_id,step,"running",&review,None)
                })?);
            },
            "cleanup"=>{
                let tree=t.tree.as_deref().ok_or_else(||err("delivery.managedRequired"))?;
                let _context=chat_steering::worktree_context_guard();
                if checkout_in_use(&db,tree)?
                    || chat_steering::department_busy(department)
                    || flow_store::unfinished_in(&db,department).map_err(|_|err("delivery.disk"))?.is_some() {
                    return Err(err("delivery.checkoutActive"))
                }
                pr=git_review::delivery::pull_request(repo,&review.branch).map_err(problem)?;
                let merged=pr.as_ref().ok_or_else(||err("delivery.cleanupUnsafe"))?;
                step="remove"; phase(&db,&event_id,step,"running",&review,Some(merged))?;
                git_review::delivery::cleanup(&roots,&t.project,tree,&review,merged).map_err(problem)?;
            },
            _=>unreachable!(),
        }
        Ok(())
    })();
    phase(&db,&event_id,step,if result.is_ok(){"done"}else{"failed"},&review,pr.as_ref())?;
    result?;
    h=history(&db,&t)?;
    Ok(json!({"review":review,"pr":pr,"removed":request.action=="cleanup","history":h,"commands":commands,"managed":t.tree.is_some()}))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn review()->Review {
        Review {branch:"feature/task".into(),head:"a".repeat(40),base:"main".into(),base_oid:"b".repeat(40),
            commits:vec!["commit".into()],changes:"file".into(),dirty:false,ignored_or_dirty:false,repository:Some("owner/repo".into())}
    }
    #[test]
    fn publication_retries_after_partial_failure_without_duplicate_prs() {
        use std::cell::{Cell,RefCell};
        struct Fake { pushed:Cell<bool>, created:Cell<bool>, fail_create:Cell<bool>, calls:RefCell<Vec<&'static str>> }
        impl Publisher for Fake {
            fn lookup(&self)->Result<Option<PullRequest>,String> {
                self.calls.borrow_mut().push("lookup");
                Ok(self.created.get().then(||PullRequest {number:1,url:"https://github.com/owner/repo/pull/1".into(),
                    state:"OPEN".into(),head:"a".repeat(40),base:"main".into()}))
            }
            fn push(&self)->Result<(),String> {self.calls.borrow_mut().push("push");self.pushed.set(true);Ok(())}
            fn create(&self)->Result<(),String> {
                self.calls.borrow_mut().push("create");
                if self.fail_create.replace(false) {return Err(err("delivery.github"))}
                self.created.set(true);Ok(())
            }
        }
        let remote=Fake {pushed:Cell::new(false),created:Cell::new(false),fail_create:Cell::new(true),calls:RefCell::new(Vec::new())};
        assert!(publish_with(&remote,&review(),|_|Ok(())).is_err());
        assert!(remote.pushed.get());
        assert!(!remote.created.get());
        assert!(publish_with(&remote,&review(),|_|Ok(())).is_ok());
        remote.calls.borrow_mut().clear();
        assert!(publish_with(&remote,&review(),|_|panic!("existing PR must not be recreated")).is_ok());
        assert_eq!(*remote.calls.borrow(),vec!["lookup"]);
        let mut changed=review();changed.head="c".repeat(40);
        assert!(publish_with(&remote,&changed,|_|Ok(())).is_err());
    }
    #[test]
    fn operations_are_serialized_by_flow() {
        let a=operation_lock("a");
        let b=operation_lock("a");
        let c=operation_lock("c");
        assert!(Arc::ptr_eq(&a,&b));
        assert!(!Arc::ptr_eq(&a,&c));
    }
    #[test]
    fn cleanup_checks_all_selections_and_unfinished_flows() {
        let db=Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE app_state(key TEXT,value TEXT);
            CREATE TABLE flows(id TEXT,status TEXT);
            CREATE TABLE flow_git_context(flow_id TEXT,snapshot TEXT);
            INSERT INTO app_state VALUES('active_worktree:other','tree');").unwrap();
        assert!(checkout_in_use(&db,"tree").unwrap());
        db.execute_batch("DELETE FROM app_state;
            INSERT INTO flows VALUES('f','interrupted');
            INSERT INTO flow_git_context VALUES('f','{\"worktreeId\":\"tree\"}');").unwrap();
        assert!(checkout_in_use(&db,"tree").unwrap());
        db.execute("UPDATE flows SET status='done'",[]).unwrap();
        assert!(!checkout_in_use(&db,"tree").unwrap());
    }
    #[test]
    fn journal_recovers_interrupted_phases_and_measures_only_recorded_actions() {
        let db=Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE flows(id TEXT PRIMARY KEY);
            CREATE TABLE flow_steps(flow_id TEXT,attempts INTEGER); INSERT INTO flows VALUES('flow');").unwrap();
        super::super::command_store::ensure_modes(&db).unwrap();
        ensure(&db).unwrap();
        let t=Task {flow:"flow".into(),department:"dept".into(),project:"repo".into(),tree:Some("tree".into()),status:"done".into(),
            created:"2026-01-01 00:00:00".into(),updated:"2026-01-01 00:01:00".into(),branch:None,initial:None,path:None};
        let r=review();
        let id=event(&db,"flow","publish",&r).unwrap();
        phase(&db,&id,"createPr","running",&r,None).unwrap();
        recover(&db).unwrap();
        let h=history(&db,&t).unwrap();
        assert_eq!(h["events"][0]["status"],"interrupted");
        assert_eq!(h["events"][0]["phase"],"createPr");
        assert_eq!(h["interventions"],1);
        assert!(h["deliverySeconds"].is_null());
        assert_eq!(h["taskSeconds"],60);
        let check=event(&db,"flow","refresh",&r).unwrap();
        phase(&db,&check,"review","done",&r,None).unwrap();
        let checked=history(&db,&t).unwrap();
        assert_eq!(checked["interventions"],1,"a PR lookup is technical activity");
        assert_eq!(checked["deliveryQueries"],1);
        let retry=event(&db,"flow","publish",&r).unwrap();
        phase(&db,&retry,"createPr","done",&r,None).unwrap();
        assert_eq!(history(&db,&t).unwrap()["interventions"],2);
        assert_eq!(history(&db,&t).unwrap()["deliveryRetries"],1);
        assert!(!history(&db,&t).unwrap()["deliverySeconds"].is_null());
    }
}
