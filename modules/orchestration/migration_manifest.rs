//! The migration manifest (`sheansuke.migration/2`): what Claude, Codex or another tool sends after reading a workflow it wants to
//! bring into Sheansuke Agents (docs/design/migration-mcp.md, sections 3.1 and 13.2).
//!
//! Pure data and rules, no database and no files: parse, validate and hash. Everything in it is untrusted text from outside the
//! app. Unknown fields are refused (nothing sneaks in paths or credentials), every text has a size limit, every Skill must say
//! where it comes from (`evidence`), and anything that looks like a secret refuses the whole manifest.
//! Nothing here writes configuration: phase M1 only previews (see migration_plan.rs); applying arrives in M2.
use super::{chat_storage, config_batch, skill_catalog};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub(super) const SCHEMA: &str = "sheansuke.migration/2";
/// Most agents of one manifest (the coordinator is separate).
pub(super) const MAX_AGENTS: usize = 30;
pub(super) const MAX_STAGES: usize = 12;
pub(super) const MAX_EVIDENCE: usize = 3;
pub(super) const MAX_NOTES: usize = 30;
const MAX_REF_CHARS: usize = 120;
const MAX_QUOTE_CHARS: usize = 300;
const MAX_NOTE_CHARS: usize = 500;
const MAX_OBJECTIVE_CHARS: usize = 500;
const MAX_LIST_ITEMS: usize = 10;
const MAX_LIST_ITEM_CHARS: usize = 120;
pub(super) const MANUAL_KINDS: [&str; 8] = ["folders", "guardrails", "mcp_server", "permissions", "skill_resources", "exact_model", "auth", "other"];
pub(super) const ON_EXISTING: [&str; 3] = ["keep", "update_instructions", "update"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Manifest {
    pub schema: String,
    pub idempotency_key: String,
    pub source: Source,
    #[serde(default)]
    pub objective: Option<String>,
    pub department: DepartmentRef,
    #[serde(default)]
    pub coordinator: Option<CoordinatorSpec>,
    #[serde(default)]
    pub agents: Vec<AgentSpec>,
    #[serde(default)]
    pub flow: Option<FlowSpec>,
    #[serde(default)]
    pub gaps: Vec<Gap>,
    #[serde(default)]
    pub assumptions: Vec<Assumption>,
    #[serde(default)]
    pub manual: Vec<Manual>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Source {
    pub tool: String,
    pub label: String,
    #[serde(default)]
    pub fingerprint: Option<String>,
}

/// Exactly one of `id` (an existing department) or `create` (a new, empty one).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct DepartmentRef {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub create: Option<CreateDepartment>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct CreateDepartment { pub name: String }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Evidence {
    #[serde(rename = "ref")]
    pub reference: String,
    pub quote: String,
}

/// Suggestions only: the user decides in the card, and only enabled providers and the models they selected are accepted.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct ProviderSpec {
    /// Empty = the source does not say: the app picks the first enabled provider (claude, codex, antigravity) and records an assumption.
    #[serde(default)]
    pub preferred: String,
    #[serde(default)]
    pub fallback: Vec<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct CoordinatorSpec {
    pub name: String,
    #[serde(default)]
    pub provider: ProviderSpec,
    pub instructions: String,
    #[serde(default)]
    pub evidence: Vec<Evidence>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Reuse {
    /// How an existing agent is found. Only "name" exists.
    #[serde(rename = "match", default = "default_match")]
    pub match_by: String,
    /// "keep" (default), "update_instructions" or "update" (instructions and Skills).
    #[serde(default = "default_on_existing")]
    pub on_existing: String,
}
fn default_match() -> String { "name".into() }
fn default_on_existing() -> String { "keep".into() }
impl Default for Reuse { fn default() -> Self { Self { match_by: default_match(), on_existing: default_on_existing() } } }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct AgentSpec {
    #[serde(rename = "ref")]
    pub reference: String,
    pub name: String,
    #[serde(default)]
    pub responsibility: Option<String>,
    #[serde(default)]
    pub inputs: Vec<String>,
    #[serde(default)]
    pub outputs: Vec<String>,
    #[serde(default)]
    pub provider: ProviderSpec,
    pub instructions: String,
    #[serde(default)]
    pub evidence: Vec<Evidence>,
    #[serde(default)]
    pub skills: Vec<SkillSpec>,
    #[serde(default)]
    pub reuse: Option<Reuse>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct SkillSpec {
    pub name: String,
    pub description: String,
    pub body: String,
    #[serde(default)]
    pub evidence: Vec<Evidence>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct FlowSpec {
    /// Stages of agent refs; the agents of one stage work at the same time.
    pub stages: Vec<Vec<String>>,
    #[serde(default)]
    pub evidence: Vec<Evidence>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Gap {
    pub about: String,
    pub what: String,
    /// "blocking" or "info".
    #[serde(default = "default_severity")]
    pub severity: String,
}
fn default_severity() -> String { "info".into() }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Assumption { pub about: String, pub what: String }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Manual {
    #[serde(default)]
    pub agent_ref: Option<String>,
    pub kind: String,
    #[serde(default)]
    pub blocking: bool,
    pub note: String,
}

/// One reason a manifest is refused: a stable code, where it is, and a sentence the sending model can act on.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub(super) struct Issue { pub code: &'static str, pub path: String, pub detail: String }
impl std::fmt::Display for Issue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "migration.{} ({}): {}", self.code, self.path, self.detail) }
}
fn issue(code: &'static str, path: impl Into<String>, detail: impl Into<String>) -> Issue { Issue { code, path: path.into(), detail: detail.into() } }

/// Parses the JSON of a manifest. Unknown fields, wrong types and a missing required field come back as ONE issue the model can fix.
pub(super) fn parse(value: &Value) -> Result<Manifest, Vec<Issue>> {
    serde_json::from_value::<Manifest>(value.clone()).map_err(|e| {
        let text = e.to_string();
        let code = if text.contains("unknown field") { "unknownField" } else { "invalidManifest" };
        vec![issue(code, "manifest", text)]
    })
}

/// Hash of what the manifest asks for. The idempotency key is NOT part of it: the same content under another key is the same plan.
pub(super) fn plan_hash(m: &Manifest) -> String {
    let mut content = m.clone();
    content.idempotency_key = String::new();
    let json = serde_json::to_string(&content).unwrap_or_default();
    format!("sha256:{}", config_batch::sha256_hex(&json))
}

fn plain(text: &str) -> bool { !text.chars().any(|c| c.is_control() && c != '\n' && c != '\t' && c != '\r') }
fn single_line(text: &str) -> bool { !text.chars().any(char::is_control) }
fn ref_ok(r: &str) -> bool { (1..=32).contains(&r.len()) && r.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-') }
/// The same rule as `agent.create` (config_kinds.rs): 1-24 letters, numbers, spaces, "-" or "_".
pub(super) fn agent_name_ok(name: &str) -> bool {
    let clean = chat_storage::clean_agent_name(name);
    (1..=24).contains(&clean.chars().count()) && clean.chars().all(|c| c.is_alphanumeric() || c == ' ' || c == '_' || c == '-')
}
pub(super) fn department_name_ok(name: &str) -> bool { let n = name.trim(); !n.is_empty() && n.chars().count() <= 40 && single_line(n) }

fn check_evidence(list: &[Evidence], path: &str, out: &mut Vec<Issue>) {
    if list.len() > MAX_EVIDENCE { out.push(issue("tooManyEvidence", path, format!("at most {MAX_EVIDENCE} evidence entries"))); }
    for (i, e) in list.iter().enumerate() {
        let p = format!("{path}[{i}]");
        let (r, q) = (e.reference.trim(), e.quote.trim());
        if r.is_empty() || r.chars().count() > MAX_REF_CHARS || !single_line(r) { out.push(issue("invalidEvidence", &p, format!("ref is a short label (1 to {MAX_REF_CHARS} characters, one line); the app never opens it"))); }
        if q.is_empty() || q.chars().count() > MAX_QUOTE_CHARS || !plain(q) { out.push(issue("invalidEvidence", &p, format!("quote is the supporting text (1 to {MAX_QUOTE_CHARS} characters)"))); }
    }
}
fn check_provider(p: &ProviderSpec, path: &str, out: &mut Vec<Issue>) {
    let id_ok = |s: &str| !s.is_empty() && s.len() <= 40 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !p.preferred.is_empty() && !id_ok(&p.preferred) { out.push(issue("invalidProvider", format!("{path}.preferred"), "a provider id such as claude, codex or antigravity")); }
    if p.fallback.len() > 4 || p.fallback.iter().any(|f| !id_ok(f)) { out.push(issue("invalidProvider", format!("{path}.fallback"), "at most 4 provider ids")); }
    for (key, v) in [("model", &p.model), ("effort", &p.effort)] {
        if let Some(v) = v { if v.is_empty() || v.len() > 80 || !v.chars().all(|c| c.is_ascii_alphanumeric() || "._-:/+".contains(c)) { out.push(issue("invalidProvider", format!("{path}.{key}"), "a plain model or thinking level id, or leave it out")); } }
    }
}
fn check_list(list: &[String], path: &str, out: &mut Vec<Issue>) {
    if list.len() > MAX_LIST_ITEMS || list.iter().any(|s| s.trim().is_empty() || s.chars().count() > MAX_LIST_ITEM_CHARS || !single_line(s)) {
        out.push(issue("invalidList", path, format!("at most {MAX_LIST_ITEMS} short one-line entries")));
    }
}

/// Every rule of the manifest that needs no database. Returns ALL the problems found (at most 25), so one answer lets the model fix them together.
pub(super) fn validate(m: &Manifest) -> Result<(), Vec<Issue>> {
    let mut out: Vec<Issue> = Vec::new();
    if m.schema != SCHEMA { out.push(issue("schema", "schema", format!("must be \"{SCHEMA}\""))); }
    let key = &m.idempotency_key;
    if key.is_empty() { out.push(issue("keyRequired", "idempotencyKey", "required: a UUID the caller keeps for the whole migration")); }
    else if !(8..=64).contains(&key.len()) || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') { out.push(issue("invalidKey", "idempotencyKey", "8 to 64 letters, digits, - or _ (a UUID works)")); }
    let (tool, label) = (m.source.tool.trim(), m.source.label.trim());
    if tool.is_empty() || tool.chars().count() > 40 || !single_line(tool) { out.push(issue("invalidSource", "source.tool", "1 to 40 characters, one line")); }
    if label.is_empty() || label.chars().count() > 120 || !single_line(label) { out.push(issue("invalidSource", "source.label", "1 to 120 characters, one line")); }
    if let Some(f) = &m.source.fingerprint { if f.len() > 80 || !f.chars().all(|c| c.is_ascii_alphanumeric() || ":-_".contains(c)) { out.push(issue("invalidSource", "source.fingerprint", "a hash or short id")); } }
    if let Some(o) = &m.objective { if o.chars().count() > MAX_OBJECTIVE_CHARS || !plain(o) { out.push(issue("invalidObjective", "objective", format!("at most {MAX_OBJECTIVE_CHARS} characters"))); } }

    match (&m.department.id, &m.department.create) {
        (Some(id), None) => if id.is_empty() || id.len() > 80 { out.push(issue("invalidDepartment", "department.id", "the id from list_departments")); },
        (None, Some(c)) => if !department_name_ok(&c.name) { out.push(issue("invalidDepartment", "department.create.name", "1 to 40 characters, one line")); },
        _ => out.push(issue("invalidDepartment", "department", "give exactly one of {\"id\": ...} (existing) or {\"create\": {\"name\": ...}}")),
    }

    let mut handles: Vec<String> = Vec::new();
    if let Some(c) = &m.coordinator {
        if !agent_name_ok(&c.name) { out.push(issue("invalidName", "coordinator.name", "1 to 24 letters, numbers, spaces, - or _")); }
        handles.push(chat_storage::agent_handle(&c.name));
        check_provider(&c.provider, "coordinator.provider", &mut out);
        check_instructions(&c.instructions, "coordinator.instructions", &mut out);
        check_evidence(&c.evidence, "coordinator.evidence", &mut out);
    }
    if m.agents.len() > MAX_AGENTS { out.push(issue("tooManyAgents", "agents", format!("at most {MAX_AGENTS} agents; split the workflow by department"))); }
    let mut refs: Vec<&str> = Vec::new();
    for (i, a) in m.agents.iter().enumerate() {
        let p = format!("agents[{i}]");
        if !ref_ok(&a.reference) { out.push(issue("invalidRef", format!("{p}.ref"), "1 to 32 characters of a-z, 0-9, - or _")); }
        else if refs.contains(&a.reference.as_str()) { out.push(issue("duplicateRef", format!("{p}.ref"), format!("\"{}\" is used twice", a.reference))); }
        refs.push(&a.reference);
        if !agent_name_ok(&a.name) { out.push(issue("invalidName", format!("{p}.name"), "1 to 24 letters, numbers, spaces, - or _")); }
        let h = chat_storage::agent_handle(&a.name);
        if handles.contains(&h) { out.push(issue("duplicateName", format!("{p}.name"), format!("\"{}\" repeats another agent or the coordinator", a.name))); }
        handles.push(h);
        if let Some(r) = &a.responsibility { if r.chars().count() > 300 || !single_line(r) { out.push(issue("invalidText", format!("{p}.responsibility"), "one line of at most 300 characters")); } }
        check_list(&a.inputs, &format!("{p}.inputs"), &mut out);
        check_list(&a.outputs, &format!("{p}.outputs"), &mut out);
        check_provider(&a.provider, &format!("{p}.provider"), &mut out);
        check_instructions(&a.instructions, &format!("{p}.instructions"), &mut out);
        check_evidence(&a.evidence, &format!("{p}.evidence"), &mut out);
        if let Some(r) = &a.reuse {
            if r.match_by != "name" { out.push(issue("invalidReuse", format!("{p}.reuse.match"), "only \"name\" exists")); }
            if !ON_EXISTING.contains(&r.on_existing.as_str()) { out.push(issue("invalidReuse", format!("{p}.reuse.onExisting"), "keep, update_instructions or update")); }
        }
        if a.skills.len() > skill_catalog::MAX_AGENT_SKILLS { out.push(issue("tooManySkills", format!("{p}.skills"), format!("at most {} Skills per agent", skill_catalog::MAX_AGENT_SKILLS))); }
        let mut names: Vec<&str> = Vec::new();
        for (j, s) in a.skills.iter().enumerate() {
            let sp = format!("{p}.skills[{j}]");
            if let Err(e) = skill_catalog::clean_skill(&s.name, &s.description, &s.body) { out.push(issue("invalidSkill", &sp, e)); }
            if names.contains(&s.name.as_str()) { out.push(issue("duplicateSkill", format!("{sp}.name"), format!("\"{}\" is used twice for this agent", s.name))); }
            names.push(&s.name);
            // "Do not invent Skills the source cannot support": a Skill without its source is refused, not just flagged.
            if s.evidence.is_empty() { out.push(issue("skillWithoutEvidence", format!("{sp}.evidence"), "every Skill needs at least one evidence entry (where in the source it comes from). If the source does not support it, leave the Skill out and list it in gaps")); }
            check_evidence(&s.evidence, &format!("{sp}.evidence"), &mut out);
        }
    }

    match &m.flow {
        None => if !m.agents.is_empty() { out.push(issue("flowRequired", "flow", "with agents, give flow.stages (use gaps if the order is unknown)")); },
        Some(f) => {
            if f.stages.is_empty() || f.stages.len() > MAX_STAGES || f.stages.iter().any(Vec::is_empty) { out.push(issue("invalidFlow", "flow.stages", format!("1 to {MAX_STAGES} non-empty stages"))); }
            let mut seen: Vec<&str> = Vec::new();
            for r in f.stages.iter().flatten() {
                if !refs.contains(&r.as_str()) { out.push(issue("unknownRef", "flow.stages", format!("\"{r}\" is not an agent ref"))); }
                else if seen.contains(&r.as_str()) { out.push(issue("duplicateAgent", "flow.stages", format!("\"{r}\" appears twice; each agent has one turn"))); }
                seen.push(r);
            }
            check_evidence(&f.evidence, "flow.evidence", &mut out);
        }
    }

    if m.gaps.len() > MAX_NOTES || m.assumptions.len() > MAX_NOTES || m.manual.len() > MAX_NOTES { out.push(issue("tooManyNotes", "gaps/assumptions/manual", format!("at most {MAX_NOTES} of each"))); }
    for (i, g) in m.gaps.iter().enumerate() {
        if !["blocking", "info"].contains(&g.severity.as_str()) { out.push(issue("invalidGap", format!("gaps[{i}].severity"), "blocking or info")); }
        note_ok(&g.about, &g.what, &format!("gaps[{i}]"), &mut out);
    }
    for (i, a) in m.assumptions.iter().enumerate() { note_ok(&a.about, &a.what, &format!("assumptions[{i}]"), &mut out); }
    for (i, x) in m.manual.iter().enumerate() {
        let p = format!("manual[{i}]");
        if !MANUAL_KINDS.contains(&x.kind.as_str()) { out.push(issue("invalidManual", format!("{p}.kind"), format!("one of {}", MANUAL_KINDS.join(", ")))); }
        if let Some(r) = &x.agent_ref { if !refs.contains(&r.as_str()) { out.push(issue("unknownRef", format!("{p}.agentRef"), format!("\"{r}\" is not an agent ref"))); } }
        if x.note.trim().is_empty() || x.note.chars().count() > MAX_NOTE_CHARS || !plain(&x.note) { out.push(issue("invalidManual", format!("{p}.note"), format!("1 to {MAX_NOTE_CHARS} characters of plain text"))); }
    }

    // Anything that looks like a key or token refuses the whole manifest: a migration never carries credentials.
    for (path, text) in texts(m) {
        if config_batch::scan_text(&text).1 { out.push(issue("secretInText", path, "this text looks like a key, token or password; remove it (credentials are never migrated)")); }
    }
    out.truncate(25);
    if out.is_empty() { Ok(()) } else { Err(out) }
}

fn note_ok(about: &str, what: &str, path: &str, out: &mut Vec<Issue>) {
    if about.trim().is_empty() || about.chars().count() > 60 || !single_line(about) { out.push(issue("invalidNote", format!("{path}.about"), "1 to 60 characters, one line")); }
    if what.trim().is_empty() || what.chars().count() > 300 || !plain(what) { out.push(issue("invalidNote", format!("{path}.what"), "1 to 300 characters")); }
}
fn check_instructions(text: &str, path: &str, out: &mut Vec<Issue>) {
    if text.trim().is_empty() { out.push(issue("emptyInstructions", path, "instructions cannot be empty; if the source gives none, leave the agent out or add a gap")); }
    else if chat_storage::clean_instructions(text).is_err() { out.push(issue("invalidInstructions", path, format!("at most {} characters and no control characters", chat_storage::MAX_INSTRUCTIONS_CHARS))); }
}

/// Every free text of the manifest with its path (for the secret check).
fn texts(m: &Manifest) -> Vec<(String, String)> {
    let mut t: Vec<(String, String)> = Vec::new();
    let mut add = |p: String, s: &str| t.push((p, s.to_owned()));
    add("source.label".into(), &m.source.label);
    if let Some(o) = &m.objective { add("objective".into(), o); }
    if let Some(c) = &m.coordinator {
        add("coordinator.instructions".into(), &c.instructions);
        for (i, e) in c.evidence.iter().enumerate() { add(format!("coordinator.evidence[{i}]"), &format!("{} {}", e.reference, e.quote)); }
    }
    for (i, a) in m.agents.iter().enumerate() {
        add(format!("agents[{i}].instructions"), &a.instructions);
        for (k, e) in a.evidence.iter().enumerate() { add(format!("agents[{i}].evidence[{k}]"), &format!("{} {}", e.reference, e.quote)); }
        for (j, s) in a.skills.iter().enumerate() {
            add(format!("agents[{i}].skills[{j}]"), &format!("{}\n{}", s.description, s.body));
            for (k, e) in s.evidence.iter().enumerate() { add(format!("agents[{i}].skills[{j}].evidence[{k}]"), &format!("{} {}", e.reference, e.quote)); }
        }
    }
    if let Some(f) = &m.flow { for (i, e) in f.evidence.iter().enumerate() { add(format!("flow.evidence[{i}]"), &format!("{} {}", e.reference, e.quote)); } }
    for (i, g) in m.gaps.iter().enumerate() { add(format!("gaps[{i}]"), &g.what); }
    for (i, a) in m.assumptions.iter().enumerate() { add(format!("assumptions[{i}]"), &a.what); }
    for (i, x) in m.manual.iter().enumerate() { add(format!("manual[{i}]"), &x.note); }
    t
}

/// An example manifest for `migration_guide` (small and valid).
pub(super) fn example() -> Value {
    json!({
        "schema": SCHEMA,
        "idempotencyKey": "7d9f2b0e-3c1a-4c55-9d1e-0a6f6a1b2c3d",
        "source": {"tool": "claude-code", "label": "Weekly newsletter pipeline"},
        "objective": "Produce and review a weekly newsletter from industry news.",
        "department": {"create": {"name": "Content Lab"}},
        "coordinator": {"name": "Lead", "provider": {"preferred": "claude", "fallback": ["codex"]},
            "instructions": "You plan the weekly newsletter: split the sections, hand each to the right agent and check the order.",
            "evidence": [{"ref": "README.md#workflow", "quote": "The director splits the sections and hands them out."}]},
        "agents": [
            {"ref": "writer", "name": "Writer", "responsibility": "Writes the sections.", "inputs": ["news list"], "outputs": ["section draft"],
             "provider": {"preferred": "claude"}, "instructions": "You write each section in a warm, direct tone.",
             "evidence": [{"ref": "agents/writer.md", "quote": "You write with a warm, direct tone."}],
             "skills": [{"name": "newsletter-tone", "description": "Tone and structure of the newsletter.", "body": "Open with a hook. One idea per paragraph.",
                         "evidence": [{"ref": "style-guide.md#tone", "quote": "Open with a hook. One idea per paragraph."}]}]},
            {"ref": "reviewer", "name": "Reviewer", "responsibility": "Checks consistency and style.", "inputs": ["section draft"], "outputs": ["reviewed section"],
             "provider": {"preferred": "codex", "fallback": ["claude"]}, "instructions": "You review each section for consistency and style.",
             "evidence": [{"ref": "agents/reviewer.md", "quote": "Review for consistency and style."}], "reuse": {"match": "name", "onExisting": "keep"}}
        ],
        "flow": {"stages": [["writer"], ["reviewer"]], "evidence": [{"ref": "README.md#order", "quote": "The writer goes first, then the reviewer."}]},
        "gaps": [{"about": "reviewer", "what": "The source does not say which criteria the reviewer uses.", "severity": "info"}],
        "assumptions": [{"about": "flow", "what": "Sequential order assumed because the reviewer needs the writer's output."}],
        "manual": [{"agentRef": "writer", "kind": "folders", "blocking": false, "note": "The source pointed to a project folder; assign it in the app."}]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid() -> Manifest { parse(&example()).expect("the example parses") }
    fn codes(m: &Manifest) -> Vec<&'static str> { validate(m).err().unwrap_or_default().into_iter().map(|i| i.code).collect() }

    #[test]
    fn the_example_manifest_is_valid() {
        assert_eq!(validate(&valid()), Ok(()));
    }

    #[test]
    fn unknown_fields_and_wrong_shapes_are_refused_with_a_clear_code() {
        let mut v = example();
        v["agents"][0]["workingFolder"] = json!("C:\\secret");
        assert_eq!(parse(&v).unwrap_err()[0].code, "unknownField");
        let mut v = example();
        v["agents"] = json!("x");
        assert_eq!(parse(&v).unwrap_err()[0].code, "invalidManifest");
        assert_eq!(parse(&json!({})).unwrap_err()[0].code, "invalidManifest");
    }

    #[test]
    fn the_key_is_required_and_not_part_of_the_plan_hash() {
        let mut m = valid();
        let hash = plan_hash(&m);
        m.idempotency_key = "another-key-0001".into();
        assert_eq!(plan_hash(&m), hash, "the same content under another key is the same plan");
        m.agents[0].instructions.push('!');
        assert_ne!(plan_hash(&m), hash);
        m.idempotency_key.clear();
        assert!(codes(&m).contains(&"keyRequired"));
        m.idempotency_key = "short".into();
        assert!(codes(&m).contains(&"invalidKey"));
    }

    #[test]
    fn a_skill_without_evidence_is_refused_and_instructions_without_it_are_not() {
        let mut m = valid();
        m.agents[0].skills[0].evidence.clear();
        assert_eq!(codes(&m), vec!["skillWithoutEvidence"]);
        let mut m = valid();
        m.agents[0].evidence.clear();
        assert_eq!(validate(&m), Ok(()), "inferred instructions are allowed; the card marks them");
    }

    #[test]
    fn department_must_name_exactly_one_of_id_or_create() {
        let mut m = valid();
        m.department = DepartmentRef { id: Some("d1".into()), create: Some(CreateDepartment { name: "x".into() }) };
        assert!(codes(&m).contains(&"invalidDepartment"));
        m.department = DepartmentRef { id: None, create: None };
        assert!(codes(&m).contains(&"invalidDepartment"));
        m.department = DepartmentRef { id: Some("d1".into()), create: None };
        assert_eq!(validate(&m), Ok(()));
        m.department = DepartmentRef { id: None, create: Some(CreateDepartment { name: "a".repeat(41) }) };
        assert!(codes(&m).contains(&"invalidDepartment"));
    }

    #[test]
    fn refs_names_and_the_flow_are_checked_together() {
        let mut m = valid();
        m.agents[1].reference = "writer".into();
        m.agents[1].name = "writer".into();
        let c = codes(&m);
        assert!(c.contains(&"duplicateRef") && c.contains(&"duplicateName"), "{c:?}");
        let mut m = valid();
        m.flow.as_mut().unwrap().stages = vec![vec!["writer".into()], vec!["writer".into(), "ghost".into()]];
        let c = codes(&m);
        assert!(c.contains(&"duplicateAgent") && c.contains(&"unknownRef"), "{c:?}");
        let mut m = valid();
        m.flow = None;
        assert_eq!(codes(&m), vec!["flowRequired"]);
        let mut m = valid();
        m.coordinator.as_mut().unwrap().name = "WRITER".into();
        assert!(codes(&m).contains(&"duplicateName"), "the coordinator is not also a worker");
    }

    #[test]
    fn a_secret_anywhere_refuses_the_manifest() {
        let mut m = valid();
        m.agents[0].instructions = "Use this key: sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGH".into();
        assert!(codes(&m).contains(&"secretInText"));
        let mut m = valid();
        m.manual[0].note = "token ghp_abcdefghijklmnopqrstuvwxyz0123456789".into();
        assert!(codes(&m).contains(&"secretInText"));
    }

    #[test]
    fn limits_apply_to_texts_lists_and_notes() {
        let mut m = valid();
        m.agents[0].instructions = "a".repeat(8001);
        m.agents[0].inputs = (0..11).map(|i| format!("i{i}")).collect();
        m.manual[0].kind = "run_command".into();
        m.gaps[0].severity = "huge".into();
        m.agents[0].evidence = vec![Evidence { reference: "r".into(), quote: "q".into() }; 4];
        let c = codes(&m);
        for wanted in ["invalidInstructions", "invalidList", "invalidManual", "invalidGap", "tooManyEvidence"] { assert!(c.contains(&wanted), "{wanted} in {c:?}"); }
        let mut m = valid();
        m.agents[0].instructions = "  ".into();
        assert!(codes(&m).contains(&"emptyInstructions"));
    }

    #[test]
    fn reuse_defaults_to_keep_and_only_known_modes_pass() {
        let mut m = valid();
        assert_eq!(m.agents[1].reuse.as_ref().unwrap().on_existing, "keep");
        m.agents[1].reuse = Some(Reuse { match_by: "name".into(), on_existing: "overwrite".into() });
        assert!(codes(&m).contains(&"invalidReuse"));
        m.agents[1].reuse = Some(Reuse { match_by: "provider".into(), on_existing: "keep".into() });
        assert!(codes(&m).contains(&"invalidReuse"), "agents are never matched by provider");
    }

    #[test]
    fn issues_read_as_a_sentence_with_the_code_and_the_path() {
        let mut m = valid();
        m.agents[0].skills[0].evidence.clear();
        let text = validate(&m).unwrap_err()[0].to_string();
        assert!(text.starts_with("migration.skillWithoutEvidence (agents[0].skills[0].evidence)"), "{text}");
    }

    #[test]
    fn provider_is_optional_but_a_named_one_is_still_checked() {
        let mut v = example();
        v["coordinator"].as_object_mut().unwrap().remove("provider");
        v["agents"][0].as_object_mut().unwrap().remove("provider");
        v["agents"][1]["provider"] = json!({"fallback": ["claude"]});
        let m = parse(&v).expect("a missing provider and a missing preferred both parse");
        assert_eq!(validate(&m), Ok(()));
        v["agents"][1]["provider"] = json!({"preferred": "Not A Provider"});
        assert!(codes(&parse(&v).unwrap()).contains(&"invalidProvider"));
    }
}
