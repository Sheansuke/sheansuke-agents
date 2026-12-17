//! The editable part of the coordinator's planning prompt (design: docs/design/coordinator-policy.md).
//!
//! Rule: what the engine parses or validates stays in `coordinator.rs` (locked); what only shapes how the model decides
//! and writes inside the fields lives here, as fixed, reviewed sentences chosen by the user's policy. The default policy
//! reproduces today's prompt byte for byte (golden files in `modules/orchestration/golden/`).

/// The user's choices. Phase 1 has no stored choices yet: only the default exists.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Policy {}

impl Policy {
    /// How and when to ask questions (point 1 of "How to work").
    pub(crate) fn ask(&self) -> &'static str { "Be decisive, not interrogative: ask AT MOST ONE short question at a time, and only when the answer would change the plan; for everything else choose a reasonable default yourself and state it (for example \"I will create them empty\") as an assumption." }
    /// What to do when the scope of a build request is unclear (point 3).
    pub(crate) fn scope(&self) -> &'static str { "SCOPE: when the user asks to create or build something (a game, a page, an app, a document), the plan includes making it, not only designing or specifying it; never silently choose the smallest scope. If it is truly unclear whether they want only a design or the finished thing, ask that ONE question (\"only the design, or also the playable game?\") before planning and do not stack other questions." }
    /// What a trivial request gets (inside point 5).
    pub(crate) fn trivial(&self) -> &'static str { "For a trivial request (one short step) do not ask anything: call propose_plan with direct=true and a one-line plan." }
    /// Whether to involve one agent or all (point 8).
    pub(crate) fn start_simple(&self) -> &'static str { "START SIMPLE: when one active agent can do the request well, give the work to that agent and skip the others with a short reason; do not involve every agent just because it exists." }
}
