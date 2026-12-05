//! Runs of the prototype's fixed Codex -> Claude pipeline, kept READ ONLY since phase D.1 replaced that pipeline with
//! the ordered flows of modules/orchestration (core.rs, flow_store.rs). Old runs are listed and their files under
//! .sheansuke/runs are left as they were; no new run can be started or approved.
use super::*;

pub(super) async fn runs(State(app): State<Shared>) -> Json<Vec<Run>> {
    let mut out: Vec<_> = app.runs.lock().await.values().cloned().collect();
    out.sort_by(|a, b| b.id.cmp(&a.id));
    Json(out)
}
pub(super) async fn events(State(app): State<Shared>, UrlPath(id): UrlPath<String>) -> Api<impl IntoResponse> {
    if !app.runs.lock().await.contains_key(&id) {
        return Err(failure(StatusCode::NOT_FOUND, "Ejecución no encontrada."));
    }
    let stream = async_stream::stream! {
        let mut revision = 0;
        loop {
            let run = app.runs.lock().await.get(&id).cloned();
            if let Some(run) = run {
                if run.revision != revision {
                    revision = run.revision;
                    let done = matches!(run.phase,Phase::Failed|Phase::Saved|Phase::Interrupted);
                    if let Ok(event) = Event::default().json_data(run) { yield Ok::<_,Infallible>(event); }
                    if done { break; }
                }
            } else { break; }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    };
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}
pub(super) fn load_runs(root: &Path) -> io::Result<HashMap<String, Run>> {
    let base = root.join(".sheansuke");
    ensure_dir(&base)?;
    let dir = base.join("runs");
    ensure_dir(&dir)?;
    let mut out = HashMap::new();
    for entry in fs::read_dir(&dir)?.filter_map(Result::ok) {
        let id = entry.file_name().to_string_lossy().into_owned();
        if Uuid::parse_str(&id).is_err() || checked_dir(&entry.path()).is_err() {
            continue;
        }
        let mut snapshots: Vec<_> = fs::read_dir(entry.path())?
            .filter_map(Result::ok)
            .filter_map(|p| {
                let path = p.path();
                if path.extension()?.to_str()? != "json" {
                    return None;
                }
                Some((path.file_stem()?.to_str()?.parse::<u32>().ok()?, path))
            })
            .collect();
        snapshots.sort_by(|a, b| b.0.cmp(&a.0));
        for (revision, path) in &snapshots {
            let Ok(data) = read_small(path, LIMIT) else {
                continue;
            };
            let Ok(mut run) = serde_json::from_str::<Run>(&data) else {
                continue;
            };
            if run.id != id || run.revision != *revision {
                continue;
            }
            run.revision = snapshots[0].0;
            if matches!(run.phase, Phase::Codex | Phase::Claude) {
                run.phase = Phase::Interrupted;
                run.detail="El motor se cerró durante la ejecución. No reinicié los agentes automáticamente.".into();
                run.revision += 1;
                new_file(
                    &entry.path().join(format!("{:04}.json", run.revision)),
                    &serde_json::to_vec(&run).map_err(io::Error::other)?,
                )?;
            }
            out.insert(id.clone(), run);
            break;
        }
    }
    Ok(out)
}
