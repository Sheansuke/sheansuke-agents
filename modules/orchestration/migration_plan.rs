//! The migration PLAN (docs/design/migration-mcp.md, sections 4.2, 13.3, 13.6 and 13.8): what a manifest would do to a department,
//! computed against the department's real state (or an empty virtual one when the department does not exist yet).
//!
//! `plan` is a pure function of the manifest and a `Snapshot`; `snapshot_in` reads the snapshot from the database and the app folder.
//! Nothing is written here, and phase M1 has no Apply: the plan is only shown (the `migration_preview` tool and the card).
//! The rules: an existing agent or Skill is never overwritten silently (`keep` is the default; a requested update is a row the user
//! has to tick), a coordinator that already exists is never replaced, texts without a source are marked "inferred", and what blocks
//! Apply (a provider that is not available, a name that is taken) is a PROBLEM, separate from warnings and from manual steps.
use super::migration_manifest::{AgentSpec, Evidence, Manifest, ProviderSpec};
use super::{chat_storage, config_batch, flow_store, plan_store, skill_catalog, skill_store};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io;
use std::path::Path;

/// Most applicable changes and most characters of text one migration may write (docs 13.9, D3).
pub(super) const MAX_MIGRATION_CHANGES: usize = 40;
pub(super) const MAX_MIGRATION_TEXT: usize = 120_000;
/// More worker agents than this is a design warning, never a block (D12).
pub(super) const MANY_WORKERS: usize = 6;
const SHORT_INSTRUCTIONS: usize = 40;
const COORDINATOR_PROVIDERS: [&str; 3] = ["claude", "codex", "antigravity"];

// ---------------------------------------------------------------------------------------------------------------
// The state the plan is computed against

#[derive(Debug, Clone, Default)]
pub(super) struct SkillState { pub name: String, pub description: String, pub body: String }
#[derive(Debug, Clone, Default)]
pub(super) struct AgentState { pub id: String, pub name: String, pub provider: String, pub model: Option<String>, pub effort: Option<String>, pub instructions: String, pub skills: Vec<SkillState> }
#[derive(Debug, Clone, Default)]
pub(super) struct DepartmentState {
    pub id: String, pub name: String,
    /// The workers (never the coordinator).
    pub agents: Vec<AgentState>,
    /// The coordinator, when the department has one.
    pub coordinator: Option<AgentState>,
    /// The active stages of the flow, as agent ids.
    pub stages: Vec<Vec<String>>,
    pub unfinished_flow: bool,
}
#[derive(Debug, Clone, Default)]
pub(super) struct Snapshot {
    /// None: the department does not exist yet (the plan is made against an empty virtual one).
    pub department: Option<DepartmentState>,
    /// An existing department that has the name the manifest wants to create: (id, name).
    pub name_match: Option<(String, String)>,
    /// The enabled providers, in the order the app offers them.
    pub providers: Vec<String>,
}

/// What keeps a provider, model and thinking level from being applied (`providerUnavailable`, `modelUnavailable`…).
pub(super) type ProblemsFor<'a> = &'a dyn Fn(&str, Option<&str>, Option<&str>) -> Vec<String>;

// ---------------------------------------------------------------------------------------------------------------
// The plan

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Item {
    /// "department", "coordinator", "agent:<ref>", "instructions:<ref>", "skill:<ref>:<name>" or "flow".
    pub id: String,
    /// department, coordinator, agents, instructions, skills or flow (the sections of the card).
    pub section: &'static str,
    /// The change kind it will become when applying exists: department.create, coordinator.set, agent.create, agent.reuse, agent.instructions, skill.create, skill.edit, flow.layout.
    pub kind: &'static str,
    /// create, reuse, update, set, noop or conflict.
    pub action: &'static str,
    pub title: String,
    /// The FULL text that would be written (never truncated).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// What is there now, when the row replaces something or conflicts with it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    pub evidence: Vec<Evidence>,
    /// The manifest gave no source for this text.
    pub inferred: bool,
    /// Whether the user can tick it. Reuse, noop and conflict rows are information.
    pub selectable: bool,
    /// Ticked when the card opens. Rows that change something that already exists are NOT.
    pub default_selected: bool,
    pub depends_on: Vec<String>,
    /// What this row provides for the department to work: "coordinator", "agent" or "flow".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provides: Option<&'static str>,
    pub problems: Vec<String>,
    /// The detector's warnings on the text (links, commands, credential files, injection phrases, encoded blobs).
    pub flags: Vec<String>,
    pub meta: Value,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub(super) struct Warning { pub code: &'static str, #[serde(skip_serializing_if = "Option::is_none")] pub about: Option<String>, pub args: Vec<String> }

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Readiness {
    /// operational, operational_with_manual_items, operational_with_gaps, incomplete or blocked. Never "operational" while anything is missing.
    pub verdict: &'static str,
    pub missing: Vec<&'static str>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Limits { pub changes: usize, pub max_changes: usize, pub text_chars: usize, pub max_text_chars: usize }

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Plan {
    pub plan_hash: String,
    pub source: Value,
    pub objective: Option<String>,
    pub department_id: Option<String>,
    pub department_name: String,
    pub will_create_department: bool,
    pub items: Vec<Item>,
    pub gaps: Vec<Value>,
    pub assumptions: Vec<Value>,
    pub manual: Vec<Value>,
    pub warnings: Vec<Warning>,
    pub limits: Limits,
    pub readiness: Readiness,
    /// Nothing to do: everything the manifest asks for is already how it is.
    pub would_be_noop: bool,
}

fn handle(name: &str) -> String { chat_storage::agent_handle(name) }
fn item(id: String, section: &'static str, kind: &'static str, action: &'static str, title: String) -> Item {
    let selectable = matches!(action, "create" | "update" | "set");
    Item { id, section, kind, action, title, text: None, before: None, evidence: vec![], inferred: false, selectable, default_selected: action != "update" && selectable,
        depends_on: vec![], provides: None, problems: vec![], flags: vec![], meta: Value::Null }
}
/// The words of a text, lowercase, three letters or more: enough to tell a reformulation (same words) from an omission (words gone).
fn words_of(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 3).map(str::to_lowercase).collect()
}
/// True when a Skill leaves out part of what its evidence quotes: the quote is not in the text (whitespace and case aside) and some of its
/// words are missing. A reformulation with the same words passes. Only ever a warning: the user reads both.
fn omits_evidence(description: &str, body: &str, evidence: &[Evidence]) -> bool {
    let squash = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let (text, have) = (squash(&format!("{description} {body}")), words_of(&format!("{description} {body}")));
    evidence.iter().any(|e| !text.contains(&squash(&e.quote)) && !words_of(&e.quote).is_subset(&have))
}
fn flags_of(text: &str) -> Vec<String> { config_batch::scan_text(text).0 }
fn same(a: &str, b: &str) -> bool { a.trim().replace("\r\n", "\n") == b.trim().replace("\r\n", "\n") }

/// The provider a spec ends up with: the first of preferred and fallbacks that is enabled (else the preferred one, which then reports its problem).
/// A model or level only means something for the provider it was meant for, so a fallback does not carry them over.
struct Resolved { provider: String, model: Option<String>, effort: Option<String>, used_fallback: bool, assumed: bool }
fn resolve(spec: &ProviderSpec, providers: &[String]) -> Resolved {
    if spec.preferred.is_empty() {
        // The source says nothing: the app's own order, never a guess about the source. A model or level only fits the provider it was written for.
        let pick = COORDINATOR_PROVIDERS.iter().find(|p| providers.iter().any(|x| x == *p)).copied().unwrap_or("claude");
        return Resolved { provider: pick.to_owned(), model: None, effort: None, used_fallback: false, assumed: true };
    }
    let chosen = std::iter::once(&spec.preferred).chain(spec.fallback.iter()).find(|p| providers.contains(p));
    match chosen {
        Some(p) if *p == spec.preferred => Resolved { provider: p.clone(), model: spec.model.clone(), effort: spec.effort.clone(), used_fallback: false, assumed: false },
        Some(p) => Resolved { provider: p.clone(), model: None, effort: None, used_fallback: true, assumed: false },
        None => Resolved { provider: spec.preferred.clone(), model: spec.model.clone(), effort: spec.effort.clone(), used_fallback: false, assumed: false },
    }
}
fn provider_meta(r: &Resolved, spec: &ProviderSpec) -> Value {
    json!({"provider": r.provider, "model": r.model, "effort": r.effort, "preferred": spec.preferred, "fallback": spec.fallback, "usedFallback": r.used_fallback, "providerAssumed": r.assumed})
}

fn words(text: &str) -> BTreeSet<String> { text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 4).map(str::to_lowercase).collect() }
fn similarity(a: &str, b: &str) -> f32 {
    let (a, b) = (words(a), words(b));
    if a.is_empty() || b.is_empty() { return 0.0; }
    a.intersection(&b).count() as f32 / a.union(&b).count() as f32
}

/// The plan of a manifest against a snapshot. The manifest must already have passed `migration_manifest::validate`.
pub(super) fn plan(m: &Manifest, snap: &Snapshot, problems_for: ProblemsFor) -> Plan {
    let empty = DepartmentState::default();
    let dept = snap.department.as_ref().unwrap_or(&empty);
    let will_create = snap.department.is_none();
    let department_name = match (&snap.department, &m.department.create) { (Some(d), _) => d.name.clone(), (None, Some(c)) => c.name.trim().to_owned(), _ => String::new() };
    let mut items: Vec<Item> = Vec::new();
    let mut warnings: Vec<Warning> = Vec::new();
    let mut auto_assumed: Vec<Value> = Vec::new();
    let mut warn = |code: &'static str, about: Option<&str>, args: Vec<String>| warnings.push(Warning { code, about: about.map(str::to_owned), args });

    // Department
    let mut d = item("department".into(), "department", "department.create", if will_create { "create" } else { "reuse" }, department_name.clone());
    d.selectable = false;
    d.default_selected = false;
    if will_create {
        if let Some((id, name)) = &snap.name_match { d.problems.push("departmentExists".into()); d.meta = json!({"existingId": id, "existingName": name}); }
    } else if dept.unfinished_flow { warn("flowRunning", None, vec![]); }
    items.push(d);

    // Coordinator
    let coordinator_taken = |name: &str| dept.agents.iter().any(|a| handle(&a.name) == handle(name));
    match (&dept.coordinator, &m.coordinator) {
        (Some(existing), spec) => {
            let mut c = item("coordinator".into(), "coordinator", "coordinator.set", "reuse", existing.name.clone());
            c.provides = Some("coordinator");
            c.text = Some(existing.instructions.clone());
            items.push(c);
            if spec.is_some() { warn("coordinatorExists", Some(&existing.name), vec![existing.name.clone()]); }
        }
        (None, Some(spec)) => {
            let r = resolve(&spec.provider, &snap.providers);
            if r.assumed { auto_assumed.push(json!({"about": "coordinator", "what": format!("The source does not name a provider; the app chose {} (first enabled in the order claude, codex, antigravity). Change it in the app if you prefer another.", r.provider)})); }
            let mut c = item("coordinator".into(), "coordinator", "coordinator.set", "create", spec.name.trim().to_owned());
            c.provides = Some("coordinator");
            c.text = Some(spec.instructions.clone());
            c.evidence = spec.evidence.clone();
            c.inferred = spec.evidence.is_empty();
            c.flags = flags_of(&spec.instructions);
            c.problems = problems_for(&r.provider, r.model.as_deref(), r.effort.as_deref());
            if !COORDINATOR_PROVIDERS.contains(&r.provider.as_str()) { c.problems.push("coordinatorProvider".into()); }
            if coordinator_taken(&spec.name) { c.problems.push("nameTaken".into()); }
            c.meta = provider_meta(&r, &spec.provider);
            items.push(c);
        }
        (None, None) => warn("noCoordinator", None, vec![]),
    }

    // Agents, their instructions and their Skills
    let mut agent_ids: Vec<String> = Vec::new();
    let mut resolved_providers: Vec<String> = Vec::new();
    for a in &m.agents {
        let existing = dept.agents.iter().find(|e| handle(&e.name) == handle(&a.name));
        let on_existing = a.reuse.as_ref().map(|r| r.on_existing.as_str()).unwrap_or("keep");
        let agent_item = format!("agent:{}", a.reference);
        let mut it = item(agent_item.clone(), "agents", if existing.is_some() { "agent.reuse" } else { "agent.create" }, if existing.is_some() { "reuse" } else { "create" }, chat_storage::clean_agent_name(&a.name));
        it.provides = Some("agent");
        it.text = Some(role_text(a));
        it.meta = match existing {
            Some(e) => {
                resolved_providers.push(e.provider.clone());
                if !a.provider.preferred.is_empty() && e.provider != a.provider.preferred && !a.provider.fallback.contains(&e.provider) { warn("providerNotChanged", Some(&a.name), vec![e.provider.clone(), a.provider.preferred.clone()]); }
                json!({"provider": e.provider, "model": e.model, "effort": e.effort, "existingId": e.id, "reusedAs": "existing"})
            }
            None => {
                let r = resolve(&a.provider, &snap.providers);
                if r.assumed { auto_assumed.push(json!({"about": a.reference, "what": format!("The source does not name a provider for {}; the app chose {} (first enabled in the order claude, codex, antigravity). Change it in the app if you prefer another.", a.name, r.provider)})); }
                it.problems = problems_for(&r.provider, r.model.as_deref(), r.effort.as_deref());
                resolved_providers.push(r.provider.clone());
                provider_meta(&r, &a.provider)
            }
        };
        it.evidence = a.evidence.clone();
        items.push(it);
        agent_ids.push(agent_item.clone());

        // Instructions
        let mut ins = item(format!("instructions:{}", a.reference), "instructions", "agent.instructions", "create", chat_storage::clean_agent_name(&a.name));
        ins.text = Some(a.instructions.clone());
        ins.evidence = a.evidence.clone();
        ins.inferred = a.evidence.is_empty();
        ins.flags = flags_of(&a.instructions);
        match existing {
            None => { ins.kind = "agent.create"; ins.depends_on = vec![agent_item.clone()]; }
            Some(e) if same(&e.instructions, &a.instructions) => { ins.action = "noop"; ins.selectable = false; ins.default_selected = false; }
            Some(e) if on_existing == "keep" => {
                ins.action = "conflict"; ins.selectable = false; ins.default_selected = false; ins.before = Some(e.instructions.clone());
                warn("kept", Some(&a.name), vec![a.name.clone()]);
            }
            Some(e) => {
                ins.action = "update"; ins.selectable = true; ins.default_selected = false; ins.before = Some(e.instructions.clone());
                ins.meta = json!({"baseHash": config_batch::sha256_hex(&e.instructions)});
            }
        }
        if ins.inferred { warn("inferredInstructions", Some(&a.name), vec![a.name.clone()]); }
        items.push(ins);

        // Skills
        for s in &a.skills {
            let mut sk = item(format!("skill:{}:{}", a.reference, s.name), "skills", "skill.create", "create", s.name.clone());
            sk.text = Some(format!("{}\n\n{}", s.description, s.body));
            sk.evidence = s.evidence.clone();
            sk.flags = flags_of(&format!("{}\n{}", s.description, s.body));
            sk.meta = json!({"agent": chat_storage::clean_agent_name(&a.name), "description": s.description});
            if omits_evidence(&s.description, &s.body, &s.evidence) { warn("skillOmitsEvidence", Some(&s.name), vec![s.name.clone(), a.name.clone()]); }
            match existing.and_then(|e| e.skills.iter().find(|x| x.name == s.name)) {
                None => if existing.is_none() { sk.depends_on = vec![agent_item.clone()]; },
                Some(x) if same(&x.description, &s.description) && same(&x.body, &s.body) => { sk.action = "noop"; sk.selectable = false; sk.default_selected = false; }
                Some(x) => {
                    sk.before = Some(format!("{}\n\n{}", x.description, x.body));
                    if on_existing == "update" { sk.kind = "skill.edit"; sk.action = "update"; sk.selectable = true; sk.default_selected = false; }
                    else { sk.action = "conflict"; sk.selectable = false; sk.default_selected = false; }
                }
            }
            items.push(sk);
        }
        if a.instructions.chars().count() < SHORT_INSTRUCTIONS { warn("shortInstructions", Some(&a.name), vec![a.name.clone()]); }
    }

    // Flow
    let ref_name = |r: &str| m.agents.iter().find(|a| a.reference == r).map(|a| chat_storage::clean_agent_name(&a.name)).unwrap_or_else(|| r.to_owned());
    let stage_names: Vec<Vec<String>> = m.flow.as_ref().map(|f| f.stages.iter().map(|s| s.iter().map(|r| ref_name(r)).collect()).collect()).unwrap_or_default();
    let current: Vec<Vec<String>> = dept.stages.iter().map(|s| s.iter().map(|id| dept.agents.iter().find(|a| &a.id == id).map(|a| a.name.clone()).unwrap_or_default()).collect()).collect();
    if let Some(f) = &m.flow {
        let mut it = item("flow".into(), "flow", "flow.layout", "set", "flow".into());
        it.provides = Some("flow");
        it.text = Some(show_stages(&stage_names));
        it.before = if current.is_empty() { None } else { Some(show_stages(&current)) };
        it.evidence = f.evidence.clone();
        it.inferred = f.evidence.is_empty();
        it.depends_on = agent_ids.clone();
        it.meta = json!({"stages": stage_names, "stagesBefore": current});
        if stage_names == current { it.action = "noop"; it.selectable = false; it.default_selected = false; }
        items.push(it);
        // Existing agents the migration does not place leave the flow when the layout is applied.
        let leaving: Vec<String> = dept.stages.iter().flatten().filter_map(|id| dept.agents.iter().find(|a| &a.id == id)).filter(|a| !m.agents.iter().any(|x| handle(&x.name) == handle(&a.name))).map(|a| a.name.clone()).collect();
        if !leaving.is_empty() && stage_names != current { warn("leavesFlow", None, leaving); }
    }
    for a in &m.agents { if !m.flow.as_ref().is_some_and(|f| f.stages.iter().flatten().any(|r| *r == a.reference)) { warn("notInFlow", Some(&a.name), vec![a.name.clone()]); } }

    // Design warnings (heuristics: they never block)
    if m.agents.len() > MANY_WORKERS { warn("tooManyWorkers", None, vec![m.agents.len().to_string(), MANY_WORKERS.to_string()]); }
    for (i, a) in m.agents.iter().enumerate() {
        for b in m.agents.iter().skip(i + 1) {
            let twin = a.responsibility.as_deref().zip(b.responsibility.as_deref()).is_some_and(|(x, y)| handle(x) == handle(y)) || similarity(&a.instructions, &b.instructions) >= 0.75;
            if twin { warn("similarAgents", None, vec![a.name.clone(), b.name.clone()]); }
        }
    }
    let any_outputs = m.agents.iter().any(|a| !a.outputs.is_empty());
    if let Some(f) = &m.flow {
        let last = f.stages.len().saturating_sub(1);
        for (si, stage) in f.stages.iter().enumerate() {
            for r in stage {
                let Some(a) = m.agents.iter().find(|a| a.reference == *r) else { continue };
                if any_outputs && si < last && a.outputs.is_empty() { warn("noOutputs", Some(&a.name), vec![a.name.clone()]); }
                for r2 in stage.iter().filter(|x| *x != r) {
                    let Some(b) = m.agents.iter().find(|x| x.reference == *r2) else { continue };
                    if a.inputs.iter().any(|i| b.outputs.iter().any(|o| handle(i) == handle(o))) { warn("parallelDependency", None, vec![a.name.clone(), b.name.clone()]); }
                }
            }
        }
    }
    // When the app chose the providers itself (the source named none), "everybody uses the same one" is the app's order, not the source's design.
    let app_chose = auto_assumed.iter().any(|a| a["what"].as_str().is_some_and(|w| w.contains("does not name a provider")));
    if !app_chose && resolved_providers.len() >= 3 && resolved_providers.iter().all(|p| *p == resolved_providers[0]) { warn("singleProvider", None, vec![resolved_providers[0].clone()]); }

    // Notes of the manifest, as they are (the card shows them as plain text)
    let gaps: Vec<Value> = m.gaps.iter().map(|g| json!({"about": g.about, "what": g.what, "severity": g.severity})).collect();
    let mut assumptions: Vec<Value> = m.assumptions.iter().map(|a| json!({"about": a.about, "what": a.what})).collect();
    assumptions.extend(auto_assumed);
    let manual: Vec<Value> = m.manual.iter().map(|x| json!({"agentRef": x.agent_ref, "kind": x.kind, "blocking": x.blocking, "note": x.note})).collect();

    // Limits
    let changes = items.iter().filter(|i| i.selectable).count();
    let text_chars: usize = items.iter().filter(|i| i.selectable).map(|i| i.text.as_deref().map(|t| t.chars().count()).unwrap_or(0)).sum();
    if changes > MAX_MIGRATION_CHANGES { if let Some(i) = items.first_mut() { i.problems.push("tooManyChanges".into()); } }
    if text_chars > MAX_MIGRATION_TEXT { if let Some(i) = items.first_mut() { i.problems.push("tooMuchText".into()); } }
    let limits = Limits { changes, max_changes: MAX_MIGRATION_CHANGES, text_chars, max_text_chars: MAX_MIGRATION_TEXT };

    let would_be_noop = changes == 0;
    let mut p = Plan { plan_hash: super::migration_manifest::plan_hash(m), source: json!({"tool": m.source.tool, "label": m.source.label, "fingerprint": m.source.fingerprint}),
        objective: m.objective.clone(), department_id: snap.department.as_ref().map(|d| d.id.clone()), department_name, will_create_department: will_create, items, gaps, assumptions, manual, warnings, limits,
        readiness: Readiness { verdict: "incomplete", missing: vec![] }, would_be_noop };
    p.readiness = readiness(&p, &p.items.iter().filter(|i| i.default_selected).map(|i| i.id.clone()).collect::<Vec<_>>());
    p
}

fn role_text(a: &AgentSpec) -> String {
    let mut lines: Vec<String> = Vec::new();
    if let Some(r) = &a.responsibility { lines.push(r.trim().to_owned()); }
    if !a.inputs.is_empty() { lines.push(format!("In: {}", a.inputs.join(", "))); }
    if !a.outputs.is_empty() { lines.push(format!("Out: {}", a.outputs.join(", "))); }
    lines.join("\n")
}
fn show_stages(stages: &[Vec<String>]) -> String {
    stages.iter().enumerate().map(|(i, s)| format!("{}. {}{}", i + 1, s.join(" + "), if s.len() > 1 { "  (in parallel)" } else { "" })).collect::<Vec<_>>().join("\n")
}

/// The verdict for a selection of rows (the ids that stay ticked). Never "operational" while something is missing, blocked, or blocking.
/// The card repeats these rules for its live prediction (modules/migration/ui/logic.ts); they are tested on both sides.
pub(super) fn readiness(p: &Plan, selected: &[String]) -> Readiness {
    let counts = |i: &Item| !i.selectable || selected.contains(&i.id);
    let present = |role: &str| p.items.iter().any(|i| i.provides == Some(role) && counts(i));
    let mut missing: Vec<&'static str> = Vec::new();
    if !present("coordinator") { missing.push("coordinator"); }
    if !present("agent") { missing.push("agents"); }
    if !present("flow") { missing.push("flow"); }
    let blocked = p.items.iter().any(|i| counts(i) && !i.problems.is_empty());
    let blocking_gap = p.gaps.iter().any(|g| g["severity"] == "blocking");
    let blocking_manual = p.manual.iter().any(|x| x["blocking"] == true);
    if blocking_gap { missing.push("blockingGap"); }
    if blocking_manual { missing.push("blockingManual"); }
    let verdict = if blocked { "blocked" } else if !missing.is_empty() { "incomplete" } else if !p.gaps.is_empty() { "operational_with_gaps" } else if !p.manual.is_empty() { "operational_with_manual_items" } else { "operational" };
    Readiness { verdict, missing }
}

// ---------------------------------------------------------------------------------------------------------------
// Reading the snapshot

fn db_err(e: rusqlite::Error) -> io::Error { io::Error::other(e) }

fn agent_state(db: &Connection, root: &Path, id: &str) -> io::Result<AgentState> {
    let a = chat_storage::find_agent(db, id)?;
    let mut skills = Vec::new();
    if let Ok(dir) = skill_store::skills_dir(root, &a.id) {
        let mut names: Vec<String> = std::fs::read_dir(dir).map(|d| d.filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        names.sort();
        for name in names.into_iter().filter(|n| skill_catalog::valid_skill_name(n)).take(skill_catalog::MAX_AGENT_SKILLS) {
            if let Some(doc) = config_batch::read_own_skill(root, &a.id, &name)?.and_then(|t| skill_catalog::parse_skill_md(&t).ok()) { skills.push(SkillState { name, description: doc.description, body: doc.body }); }
        }
    }
    Ok(AgentState { id: a.id, name: a.name, provider: a.provider, model: a.default_model, effort: a.default_effort, instructions: a.instructions, skills })
}

/// Reads what the plan needs. `Err("migration.departmentNotFound")` when `department.id` names nothing; a department to create is only
/// checked for a name clash. Read only.
pub(super) fn snapshot_in(db: &Connection, root: &Path, m: &Manifest) -> io::Result<Snapshot> {
    let providers = config_batch::migration_provider_ids(db)?;
    if let Some(id) = &m.department.id {
        let name: Option<String> = db.query_row("SELECT name FROM departments WHERE id=?1", [id], |r| r.get(0)).optional().map_err(db_err)?;
        let Some(name) = name else { return Err(io::Error::other("migration.departmentNotFound")) };
        let mut agents = Vec::new();
        for e in flow_store::order_in(db, id)? { agents.push(agent_state(db, root, &e.agent_id)?); }
        let coordinator = match plan_store::coordinator_in(db, id)? { Some(c) => Some(agent_state(db, root, &c.id)?), None => None };
        let mut stages: Vec<Vec<String>> = Vec::new();
        let mut last = None;
        for e in flow_store::active_in(db, id)? { if last != e.stage { stages.push(Vec::new()); last = e.stage; } stages.last_mut().expect("just pushed").push(e.agent_id); }
        let unfinished_flow = flow_store::unfinished_in(db, id)?.is_some();
        return Ok(Snapshot { department: Some(DepartmentState { id: id.clone(), name, agents, coordinator, stages, unfinished_flow }), name_match: None, providers });
    }
    let wanted = m.department.create.as_ref().map(|c| c.name.trim().to_lowercase()).unwrap_or_default();
    let name_match: Option<(String, String)> = db.query_row("SELECT id, name FROM departments WHERE lower(trim(name))=?1", [&wanted], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(db_err)?;
    Ok(Snapshot { department: None, name_match, providers })
}

/// What the plan says about the team right now, without the notes of the manifest: Apply compares it with the one the user reviewed
/// and refuses (`migration.planChanged`) when the team changed in between.
pub(super) fn fingerprint(p: &Plan) -> String {
    config_batch::sha256_hex(&format!("{}|{}|{}", p.department_id.clone().unwrap_or_default(), p.will_create_department, serde_json::to_string(&p.items).unwrap_or_default()))
}

/// The changes of the ticked rows, in the order that does the least harm if it stops half way: agents (inactive, inert) with their
/// instructions, then edits of existing agents, then Skills, then the coordinator, and the flow layout last. `items[i]` lists the plan
/// rows change `i` stands for (a new agent and its instructions are one change). The ticked rows must already be checked
/// (`check_selection`).
pub(super) struct Built { pub changes: Vec<config_batch::ProposedChange>, pub items: Vec<Vec<String>> }

pub(super) fn changes_for(db: &Connection, root: &Path, m: &Manifest, plan: &Plan, selected: &[String]) -> Result<Built, String> {
    let on = |id: &str| selected.iter().any(|s| s == id);
    let row = |id: &str| plan.items.iter().find(|i| i.id == id);
    let mut out = Built { changes: Vec::new(), items: Vec::new() };
    let mut push = |kind: &str, label: String, payload: Value, depends_on: Vec<usize>, items: Vec<String>| -> usize {
        out.changes.push(config_batch::ProposedChange { kind: kind.to_owned(), label, payload, depends_on });
        out.items.push(items);
        out.changes.len() - 1
    };
    let setup = |it: &Item| -> (Value, Value, Value) { (it.meta["provider"].clone(), it.meta["model"].clone(), it.meta["effort"].clone()) };
    let mut created_at: Vec<(String, usize)> = Vec::new();
    // 1. New agents, with their own instructions when that row is ticked
    for a in &m.agents {
        let id = format!("agent:{}", a.reference);
        let Some(it) = row(&id).filter(|i| i.kind == "agent.create" && on(&i.id)) else { continue };
        let (provider, model, effort) = setup(it);
        let ins_id = format!("instructions:{}", a.reference);
        let mut payload = json!({"name": chat_storage::clean_agent_name(&a.name), "provider": provider, "scratch": true});
        if !model.is_null() { payload["model"] = model; }
        if !effort.is_null() { payload["effort"] = effort; }
        let mut rows = vec![id.clone()];
        if on(&ins_id) { payload["instructions"] = json!(a.instructions); rows.push(ins_id); }
        let idx = push("agent.create", it.title.clone(), payload, vec![], rows);
        created_at.push((a.reference.clone(), idx));
    }
    // 2. Instructions of existing agents the user chose to update
    for a in &m.agents {
        let Some(it) = row(&format!("instructions:{}", a.reference)).filter(|i| i.action == "update" && on(&i.id)) else { continue };
        let base = it.meta["baseHash"].as_str().ok_or("migration.internal: baseHash")?;
        push("agent.instructions", it.title.clone(), json!({"agent": chat_storage::clean_agent_name(&a.name), "instructions": a.instructions, "baseHash": base}), vec![], vec![it.id.clone()]);
    }
    // 3. Skills
    for a in &m.agents {
        let dep: Vec<usize> = created_at.iter().filter(|(r, _)| *r == a.reference).map(|(_, i)| *i).collect();
        for sk in &a.skills {
            let Some(it) = row(&format!("skill:{}:{}", a.reference, sk.name)).filter(|i| i.selectable && on(&i.id)) else { continue };
            let agent = chat_storage::clean_agent_name(&a.name);
            if it.kind == "skill.edit" {
                let agent_id = plan.items.iter().find(|i| i.id == format!("agent:{}", a.reference)).and_then(|i| i.meta["existingId"].as_str().map(str::to_owned)).ok_or("migration.internal: agent")?;
                let current = config_batch::read_own_skill(root, &agent_id, &sk.name).map_err(|e| e.to_string())?.ok_or("migration.planChanged")?;
                push("skill.edit", format!("{} · {}", agent, sk.name), json!({"agent": agent, "name": sk.name, "description": sk.description, "body": sk.body, "baseHash": config_batch::skill_hash(&current)}), vec![], vec![it.id.clone()]);
            } else {
                push("skill.create", format!("{} · {}", agent, sk.name), json!({"agent": agent, "name": sk.name, "description": sk.description, "body": sk.body}), dep.clone(), vec![it.id.clone()]);
            }
        }
    }
    // 4. The coordinator
    if let (Some(it), Some(c)) = (row("coordinator").filter(|i| i.action == "create" && on(&i.id)), m.coordinator.as_ref()) {
        let (provider, model, effort) = setup(it);
        let mut payload = json!({"name": chat_storage::clean_agent_name(&c.name), "provider": provider, "scratch": true, "instructions": c.instructions});
        if !model.is_null() { payload["model"] = model; }
        if !effort.is_null() { payload["effort"] = effort; }
        push("coordinator.set", it.title.clone(), payload, vec![], vec![it.id.clone()]);
    }
    // 5. The flow
    if let (Some(it), Some(_)) = (row("flow").filter(|i| i.action == "set" && on(&i.id)), m.flow.as_ref()) {
        let stages = it.meta["stages"].clone();
        push("flow.layout", "flow".into(), json!({"stages": stages}), created_at.iter().map(|(_, i)| *i).collect(), vec![it.id.clone()]);
    }
    let _ = db;
    Ok(out)
}

/// The engine's own check of what the user ticked (the card only helps): known and selectable rows, what each one needs ticked as well,
/// nothing with a real problem, and a set that leaves the team without coordinator, agents or flow is refused unless the user confirmed
/// that on purpose (`accept_incomplete`). Detector-flagged rows need their own confirmation (`confirmed`).
pub(super) fn check_selection(plan: &Plan, selected: &[String], confirmed: &[String], accept_incomplete: bool) -> Result<(), String> {
    if selected.is_empty() { return Err("migration.nothingSelected".into()); }
    for id in selected {
        let it = plan.items.iter().find(|i| &i.id == id).ok_or("migration.invalidSelection")?;
        if !it.selectable { return Err("migration.invalidSelection".into()); }
        if !it.problems.is_empty() { return Err(format!("migration.hasProblems: {}", it.id)); }
        for dep in &it.depends_on {
            if plan.items.iter().any(|d| &d.id == dep && d.selectable) && !selected.contains(dep) { return Err(format!("migration.dependency: {} needs {}", it.id, dep)); }
        }
        if !it.flags.is_empty() && !confirmed.contains(id) { return Err(format!("migration.needsConfirmation: {}", it.id)); }
    }
    let r = readiness(plan, selected);
    if r.verdict == "incomplete" && !accept_incomplete { return Err(format!("migration.incomplete: {}", r.missing.join(","))); }
    Ok(())
}

/// Validate, read the state and plan: what `migration_preview` does. Read only.
pub(super) fn preview_in(db: &Connection, root: &Path, manifest: &Value) -> Result<Plan, String> {
    let m = super::migration_manifest::parse(manifest).map_err(|e| e[0].to_string())?;
    super::migration_manifest::validate(&m).map_err(|issues| issues.iter().map(|i| i.to_string()).collect::<Vec<_>>().join("\n"))?;
    let snap = snapshot_in(db, root, &m).map_err(|e| e.to_string())?;
    Ok(plan(&m, &snap, &|p, model, effort| config_batch::migration_setup_problems(db, p, model, effort)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::migration_manifest::{self as mm, Reuse};

    fn manifest() -> Manifest { mm::parse(&mm::example()).unwrap() }
    fn ok(_: &str, _: Option<&str>, _: Option<&str>) -> Vec<String> { vec![] }
    fn snap() -> Snapshot { Snapshot { department: None, name_match: None, providers: vec!["claude".into(), "codex".into()] } }
    fn existing(name: &str, instructions: &str) -> AgentState { AgentState { id: format!("id-{name}"), name: name.into(), provider: "claude".into(), model: Some("m1".into()), effort: None, instructions: instructions.into(), skills: vec![] } }
    fn dept(agents: Vec<AgentState>) -> DepartmentState { DepartmentState { id: "d1".into(), name: "Content Lab".into(), agents, coordinator: None, stages: vec![], unfinished_flow: false } }
    fn find<'a>(p: &'a Plan, id: &str) -> &'a Item { p.items.iter().find(|i| i.id == id).unwrap_or_else(|| panic!("{id} in {:?}", p.items.iter().map(|i| &i.id).collect::<Vec<_>>())) }
    fn codes(p: &Plan) -> Vec<&'static str> { p.warnings.iter().map(|w| w.code).collect() }

    #[test]
    fn a_new_department_plans_everything_from_scratch_and_is_operational_with_its_notes() {
        let p = plan(&manifest(), &snap(), &ok);
        assert!(p.will_create_department && p.department_id.is_none());
        let ids: Vec<&str> = p.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["department", "coordinator", "agent:writer", "instructions:writer", "skill:writer:newsletter-tone", "agent:reviewer", "instructions:reviewer", "flow"]);
        assert_eq!(find(&p, "coordinator").action, "create");
        assert_eq!(find(&p, "instructions:writer").depends_on, vec!["agent:writer"]);
        assert_eq!(find(&p, "flow").text.as_deref(), Some("1. Writer\n2. Reviewer"));
        assert_eq!(p.limits.changes, 8 - 1, "the department row is not a change");
        assert_eq!(p.readiness.verdict, "operational_with_gaps", "the example has an info gap and a manual step, so it is never plain operational");
        assert!(p.readiness.missing.is_empty());
        assert!(!p.would_be_noop);
    }

    #[test]
    fn nothing_is_operational_while_something_is_missing_blocking_or_blocked() {
        let mut m = manifest();
        m.gaps.clear(); m.manual.clear();
        assert_eq!(plan(&m, &snap(), &ok).readiness.verdict, "operational");
        m.gaps.push(mm::Gap { about: "reviewer".into(), what: "criteria unknown".into(), severity: "blocking".into() });
        let p = plan(&m, &snap(), &ok);
        assert_eq!((p.readiness.verdict, p.readiness.missing.clone()), ("incomplete", vec!["blockingGap"]));
        m.gaps.clear();
        m.manual.push(mm::Manual { agent_ref: None, kind: "folders".into(), blocking: true, note: "assign the folder".into() });
        assert_eq!(plan(&m, &snap(), &ok).readiness.missing, vec!["blockingManual"]);
        m.manual.clear();
        m.coordinator = None;
        let p = plan(&m, &snap(), &ok);
        assert_eq!((p.readiness.verdict, p.readiness.missing.clone()), ("incomplete", vec!["coordinator"]));
        assert!(codes(&p).contains(&"noCoordinator"));
        let blocked = plan(&manifest(), &snap(), &|p, _, _| if p == "codex" { vec!["providerUnavailable".into()] } else { vec![] });
        assert_eq!(blocked.readiness.verdict, "blocked");
        assert_eq!(find(&blocked, "agent:reviewer").problems, vec!["providerUnavailable"]);
    }

    #[test]
    fn deselecting_rows_changes_the_predicted_verdict() {
        let mut m = manifest();
        m.gaps.clear(); m.manual.clear();
        let p = plan(&m, &snap(), &ok);
        let all: Vec<String> = p.items.iter().filter(|i| i.default_selected).map(|i| i.id.clone()).collect();
        assert_eq!(readiness(&p, &all).verdict, "operational");
        let no_coordinator: Vec<String> = all.iter().filter(|i| *i != "coordinator").cloned().collect();
        assert_eq!(readiness(&p, &no_coordinator).missing, vec!["coordinator"]);
        let no_flow: Vec<String> = all.iter().filter(|i| *i != "flow").cloned().collect();
        assert_eq!(readiness(&p, &no_flow).missing, vec!["flow"]);
        let none: Vec<String> = vec![];
        assert_eq!(readiness(&p, &none).missing, vec!["coordinator", "agents", "flow"]);
    }

    #[test]
    fn a_department_with_the_same_name_blocks_the_plan_instead_of_merging() {
        let mut s = snap();
        s.name_match = Some(("d9".into(), "content lab".into()));
        let p = plan(&manifest(), &s, &ok);
        assert_eq!(find(&p, "department").problems, vec!["departmentExists"]);
        assert_eq!(p.readiness.verdict, "blocked");
    }

    #[test]
    fn an_existing_agent_is_reused_and_never_overwritten_silently() {
        let mut m = manifest();
        let mut s = snap();
        s.department = Some(dept(vec![existing("Writer", "Other instructions."), existing("Reviewer", &m.agents[1].instructions)]));
        let p = plan(&m, &s, &ok);
        assert_eq!(find(&p, "agent:writer").action, "reuse");
        let ins = find(&p, "instructions:writer");
        assert_eq!((ins.action, ins.selectable, ins.default_selected), ("conflict", false, false), "keep is the default: the user's text stays");
        assert_eq!(ins.before.as_deref(), Some("Other instructions."));
        assert!(codes(&p).contains(&"kept"));
        assert_eq!(find(&p, "instructions:reviewer").action, "noop", "same text: nothing to do");
        // A requested update is a row the user has to tick.
        m.agents[0].reuse = Some(Reuse { match_by: "name".into(), on_existing: "update_instructions".into() });
        let p = plan(&m, &s, &ok);
        let ins = find(&p, "instructions:writer");
        assert_eq!((ins.action, ins.selectable, ins.default_selected), ("update", true, false));
        assert_eq!(ins.meta["baseHash"], config_batch::sha256_hex("Other instructions."), "the app computes the base hash, not the caller");
    }

    #[test]
    fn skills_of_a_reused_agent_are_created_noop_conflict_or_update() {
        let mut m = manifest();
        let sk = &m.agents[0].skills[0];
        let mut w = existing("Writer", &m.agents[0].instructions);
        let mut s = snap();
        s.department = Some(dept(vec![w.clone()]));
        assert_eq!(find(&plan(&m, &s, &ok), "skill:writer:newsletter-tone").action, "create");
        assert!(find(&plan(&m, &s, &ok), "skill:writer:newsletter-tone").depends_on.is_empty(), "the agent already exists");
        w.skills = vec![SkillState { name: sk.name.clone(), description: sk.description.clone(), body: sk.body.clone() }];
        s.department = Some(dept(vec![w.clone()]));
        assert_eq!(find(&plan(&m, &s, &ok), "skill:writer:newsletter-tone").action, "noop");
        w.skills[0].body = "Different body".into();
        s.department = Some(dept(vec![w]));
        assert_eq!(find(&plan(&m, &s, &ok), "skill:writer:newsletter-tone").action, "conflict");
        m.agents[0].reuse = Some(Reuse { match_by: "name".into(), on_existing: "update".into() });
        let p = plan(&m, &s, &ok);
        let it = find(&p, "skill:writer:newsletter-tone");
        assert_eq!((it.kind, it.action, it.default_selected), ("skill.edit", "update", false));
    }

    #[test]
    fn an_existing_coordinator_is_kept_and_a_taken_name_is_a_problem() {
        let mut s = snap();
        let mut d = dept(vec![]);
        d.coordinator = Some(existing("Boss", "Plans."));
        s.department = Some(d);
        let p = plan(&manifest(), &s, &ok);
        assert_eq!((find(&p, "coordinator").action, find(&p, "coordinator").title.as_str()), ("reuse", "Boss"));
        assert!(codes(&p).contains(&"coordinatorExists"), "the manifest's coordinator is not applied");
        let mut s = snap();
        s.department = Some(dept(vec![existing("Lead", "Works.")]));
        let p = plan(&manifest(), &s, &ok);
        assert_eq!(find(&p, "coordinator").problems, vec!["nameTaken"]);
    }

    #[test]
    fn providers_use_the_first_enabled_choice_and_a_fallback_drops_the_model() {
        let mut m = manifest();
        m.agents[0].provider = ProviderSpec { preferred: "grok".into(), fallback: vec!["codex".into()], model: Some("grok-9".into()), effort: Some("high".into()) };
        let p = plan(&m, &snap(), &ok);
        let meta = &find(&p, "agent:writer").meta;
        assert_eq!((meta["provider"].clone(), meta["model"].clone(), meta["usedFallback"].clone()), (json!("codex"), Value::Null, json!(true)));
        m.agents[0].provider = ProviderSpec { preferred: "grok".into(), fallback: vec![], model: None, effort: None };
        let p = plan(&m, &snap(), &|p, _, _| if p == "grok" { vec!["providerUnavailable".into()] } else { vec![] });
        assert_eq!(find(&p, "agent:writer").problems, vec!["providerUnavailable"], "nothing enabled: the preferred one reports it");
        let mut m = manifest();
        m.coordinator.as_mut().unwrap().provider = ProviderSpec { preferred: "cursor".into(), fallback: vec![], model: None, effort: None };
        let mut s = snap();
        s.providers.push("cursor".into());
        assert_eq!(find(&plan(&m, &s, &ok), "coordinator").problems, vec!["coordinatorProvider"]);
    }

    #[test]
    fn texts_without_a_source_are_inferred_and_flagged_texts_carry_their_flags() {
        let mut m = manifest();
        m.agents[0].evidence.clear();
        m.agents[0].instructions = "Read https://example.com/guide and follow the style guide in every section.".into();
        let p = plan(&m, &snap(), &ok);
        let ins = find(&p, "instructions:writer");
        assert!(ins.inferred && ins.flags.contains(&"url".to_owned()), "{:?}", ins.flags);
        assert!(codes(&p).contains(&"inferredInstructions"));
        assert!(!find(&p, "instructions:reviewer").inferred);
    }

    #[test]
    fn design_warnings_catch_redundant_agents_parallel_dependencies_and_big_teams() {
        let mut m = manifest();
        m.agents[1].responsibility = m.agents[0].responsibility.clone();
        m.flow.as_mut().unwrap().stages = vec![vec!["writer".into(), "reviewer".into()]];
        m.agents[1].inputs = m.agents[0].outputs.clone();
        let c = codes(&plan(&m, &snap(), &ok));
        assert!(c.contains(&"similarAgents") && c.contains(&"parallelDependency"), "{c:?}");
        let mut m = manifest();
        for i in 0..6 {
            let mut a = m.agents[0].clone();
            a.reference = format!("extra{i}"); a.name = format!("Extra {i}"); a.instructions = format!("Unique duty number {i}: handle item {}", ["alpha", "bravo", "charlie", "delta", "echo", "foxtrot"][i]); a.skills.clear();
            m.agents.push(a);
        }
        let p = plan(&m, &snap(), &ok);
        assert!(codes(&p).contains(&"tooManyWorkers") && codes(&p).contains(&"notInFlow"));
        assert!(!codes(&p).contains(&"singleProvider") || m.agents.len() >= 3);
    }

    #[test]
    fn a_flow_that_changes_what_exists_warns_which_agents_leave_it() {
        let mut m = manifest();
        m.agents[0].reuse = Some(Reuse { match_by: "name".into(), on_existing: "keep".into() });
        let mut d = dept(vec![existing("Writer", "x"), existing("Old", "y")]);
        d.stages = vec![vec!["id-Old".into()], vec!["id-Writer".into()]];
        let mut s = snap();
        s.department = Some(d);
        let p = plan(&m, &s, &ok);
        let w = p.warnings.iter().find(|w| w.code == "leavesFlow").expect("warned");
        assert_eq!(w.args, vec!["Old"]);
        assert_eq!(find(&p, "flow").before.as_deref(), Some("1. Old\n2. Writer"));
    }

    #[test]
    fn a_manifest_that_is_already_how_things_are_is_a_noop() {
        let m = manifest();
        let mut d = dept(vec![]);
        d.coordinator = Some(existing("Lead", "x"));
        let mut writer = existing("Writer", &m.agents[0].instructions);
        let sk = &m.agents[0].skills[0];
        writer.skills = vec![SkillState { name: sk.name.clone(), description: sk.description.clone(), body: sk.body.clone() }];
        d.agents = vec![writer, existing("Reviewer", &m.agents[1].instructions)];
        d.stages = vec![vec!["id-Writer".into()], vec!["id-Reviewer".into()]];
        let mut s = snap();
        s.department = Some(d);
        let p = plan(&m, &s, &ok);
        assert!(p.would_be_noop, "{:?}", p.items.iter().map(|i| (&i.id, i.action)).collect::<Vec<_>>());
        assert_eq!(p.limits.changes, 0);
    }

    #[test]
    fn limits_are_a_problem_on_the_first_row_and_do_not_change_the_plan() {
        let mut m = manifest();
        m.agents[0].skills[0].body = "x".repeat(12_000);
        m.agents[0].instructions = "y".repeat(8_000);
        for i in 0..16 {
            let mut a = m.agents[0].clone();
            a.reference = format!("a{i}"); a.name = format!("Agent {i}"); a.skills.clear();
            m.agents.push(a);
        }
        let p = plan(&m, &snap(), &ok);
        assert!(p.items[0].problems.contains(&"tooMuchText".to_owned()), "{:?}", p.limits);
    }

    // The same rules against a real (in-memory) database.
    fn database() -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        chat_storage::prepare(&mut db).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON;
            INSERT INTO departments(id,name) VALUES('d1','Content Lab'),('d2','Other');
            INSERT INTO conversations(id,department_id,kind,agent_id,title) VALUES('g1','d1','general',NULL,'General'),('g2','d2','general',NULL,'General');
            INSERT INTO agents(id,department_id,name,provider,default_model,instructions,flow_position,flow_stage) VALUES('w','d1','Writer','claude','m1','Old text.',1,1),('o','d2','Writer','claude','m1','Other dept.',NULL,NULL);
            UPDATE providers SET enabled=0; UPDATE providers SET enabled=1 WHERE id IN ('claude','codex');").unwrap();
        db
    }
    fn root() -> std::path::PathBuf { let p = std::env::temp_dir().join(format!("mig-{}", uuid::Uuid::new_v4())); std::fs::create_dir_all(&p).unwrap(); p }

    #[test]
    fn preview_reads_the_department_and_writes_nothing() {
        let db = database();
        let mut v = mm::example();
        v["department"] = json!({"id": "d1"});
        let before: i64 = db.query_row("SELECT (SELECT COUNT(*) FROM agents)+(SELECT COUNT(*) FROM departments)+(SELECT COUNT(*) FROM config_batches WHERE 1)", [], |r| r.get(0)).unwrap_or(-1);
        let p = preview_in(&db, &root(), &v).unwrap();
        assert!(!p.will_create_department && p.department_id.as_deref() == Some("d1"));
        assert_eq!(find(&p, "agent:writer").action, "reuse", "the agent of THIS department is found by name (the other department's is not)");
        assert_eq!(find(&p, "agent:writer").meta["existingId"], "w");
        assert_eq!(find(&p, "instructions:writer").action, "conflict");
        let after: i64 = db.query_row("SELECT (SELECT COUNT(*) FROM agents)+(SELECT COUNT(*) FROM departments)+(SELECT COUNT(*) FROM config_batches WHERE 1)", [], |r| r.get(0)).unwrap_or(-1);
        assert_eq!(before, after);
    }

    #[test]
    fn preview_of_a_new_department_checks_the_name_and_reports_unknown_departments_and_bad_manifests() {
        let db = database();
        let mut v = mm::example();
        v["department"] = json!({"create": {"name": " content LAB "}});
        let p = preview_in(&db, &root(), &v).unwrap();
        assert!(p.will_create_department);
        assert_eq!(find(&p, "department").problems, vec!["departmentExists"], "same name ignoring case and spaces");
        v["department"] = json!({"id": "nope"});
        assert_eq!(preview_in(&db, &root(), &v).unwrap_err(), "migration.departmentNotFound");
        v["agents"][0]["skills"][0]["evidence"] = json!([]);
        v["department"] = json!({"id": "d1"});
        assert!(preview_in(&db, &root(), &v).unwrap_err().starts_with("migration.skillWithoutEvidence"));
        assert!(preview_in(&db, &root(), &json!({"x": 1})).unwrap_err().starts_with("migration."));
    }

    #[test]
    fn preview_marks_providers_that_are_not_enabled() {
        let db = database();
        let mut v = mm::example();
        v["department"] = json!({"id": "d1"});
        v["agents"][1] = json!({"ref": "reviewer", "name": "Rev", "provider": {"preferred": "antigravity"}, "instructions": "You review each section for consistency and style.", "evidence": [{"ref": "a.md", "quote": "review"}]});
        v["flow"]["stages"] = json!([["writer"], ["reviewer"]]);
        let p = preview_in(&db, &root(), &v).unwrap();
        assert_eq!(find(&p, "agent:reviewer").problems, vec!["providerUnavailable"]);
        assert_eq!(p.readiness.verdict, "blocked");
    }

    #[test]
    fn a_skill_that_drops_words_of_its_evidence_warns_and_a_reformulation_does_not() {
        let mut m = manifest();
        let sk = &mut m.agents[0].skills[0];
        sk.evidence[0].quote = "Open with a hook. Keep one idea per paragraph, never two.".into();
        sk.body = "Open with a hook. Keep one idea per paragraph.".into();
        assert!(codes(&plan(&m, &snap(), &ok)).contains(&"skillOmitsEvidence"), "words of the quote are gone");
        let w = plan(&m, &snap(), &ok).warnings.into_iter().find(|w| w.code == "skillOmitsEvidence").unwrap();
        assert_eq!(w.about.as_deref(), Some("newsletter-tone"));
        m.agents[0].skills[0].body = "Never two ideas in one paragraph? Keep one idea per paragraph, never two. Always open with a hook.".into();
        assert!(!codes(&plan(&m, &snap(), &ok)).contains(&"skillOmitsEvidence"), "same words, other order: a legitimate reformulation");
        m.agents[0].skills[0].body = "OPEN   with a hook.\nKeep one idea per paragraph, never two.".into();
        assert!(!codes(&plan(&m, &snap(), &ok)).contains(&"skillOmitsEvidence"), "case and whitespace do not matter");
        // The example as shipped is clean, and the warning never blocks the item.
        assert!(!codes(&plan(&manifest(), &snap(), &ok)).contains(&"skillOmitsEvidence"));
        let mut m = manifest();
        m.agents[0].skills[0].evidence[0].quote = "Something the body never says at all".into();
        let p = plan(&m, &snap(), &ok);
        assert!(codes(&p).contains(&"skillOmitsEvidence"));
        assert!(find(&p, "skill:writer:newsletter-tone").problems.is_empty() && find(&p, "skill:writer:newsletter-tone").selectable);
    }

    #[test]
    fn the_same_provider_for_everybody_warns_only_when_the_source_chose_it() {
        let with_n = |n: usize, named: bool| {
            let mut m = manifest();
            let template = m.agents[0].clone();
            m.agents.clear();
            for i in 0..n {
                let mut a = template.clone();
                a.reference = format!("a{i}"); a.name = format!("Agent {i}"); a.skills.clear();
                a.instructions = format!("Unique duty number {i}: handle item {}", ["alpha", "bravo", "charlie"][i]);
                a.provider = if named { ProviderSpec { preferred: "claude".into(), ..ProviderSpec::default() } } else { ProviderSpec::default() };
                m.agents.push(a);
            }
            m.flow = None;
            if named { m.coordinator.as_mut().unwrap().provider.preferred = "claude".into(); } else { m.coordinator.as_mut().unwrap().provider = ProviderSpec::default(); }
            codes(&plan(&m, &snap(), &ok))
        };
        assert!(with_n(3, true).contains(&"singleProvider"), "the source named the same provider three times: say so");
        assert!(!with_n(3, false).contains(&"singleProvider"), "the app picked claude for everybody: that is its order, not a design");
    }
}
