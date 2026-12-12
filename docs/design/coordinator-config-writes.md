# Design: the coordinator writes department configuration

Status: DESIGN ONLY. Nothing here is built. Decisions below were taken by the project owner on 2026-12-12 (each one is marked **Decided**).

## 1. Goal

Today the planning coordinator only plans: it assigns tasks inside the flow the user configured and may *suggest* changes. This design lets it also **change the team setup when the user asks for it**: create agents, create or edit Skills, and reorder or activate agents in the flow. The model never writes anything. It *proposes* a batch; the app validates it, shows a preview, and applies only what the user confirms.

The base is the mechanism of PR 45 (`modules/orchestration/advice.rs`): preview, Apply, Undo with a guard, a changes table and Output log. This design generalizes it; it does not replace it.

## 2. Decisions

| # | Question | Decided |
|---|---|---|
| 1 | Ceiling of what it may change | **B**: flow order/stages/activation, new agents, and Skills (create or edit). It does **not** rewrite the instructions of existing agents. |
| 2 | Configuration of a new agent | The coordinator **may propose provider, model and effort** among the providers enabled in the app. The preview shows them and marks them when they differ from the department's usual configuration. |
| 3 | How permission is requested | **One batch card with a checkbox per change**. The user unticks what they don't want; one Apply executes the ticked changes, all or nothing. |
| 4 | Undo and log | **Undo per batch**, refused if something changed afterwards (as in PR 45). Log in the Output panel plus a table with full before/after. |
| 5 | Switch | **A second switch**, per department, under the coordinator switch, **off by default**: "Allow the coordinator to propose configuration". The planner keeps working exactly as today with it off. |

Also fixed by earlier decisions: never deletes, never automatic, explicit confirmation every time, the app must work well without it, guardrails are edited only in the app (never by an inbound MCP), and the coordinator's quality is measured before more is piled on it.

Assumption to confirm: the coordinator proposes configuration **only when the user asks for it in the coordinator chat** (for example "add a reviewer after the developer"). It never starts such a proposal on its own. The existing redundancy notice of PR 45 stays as the only unprompted suggestion.

## 3. What it can and cannot do

Allowed, as *proposed changes* in a batch:

1. **Create agent**: name, instructions, provider, model, effort. It is created in the department, inactive until the batch also places it in the flow.
2. **Create Skill** on an agent (new SKILL.md only; name, description, body under the existing limits: 12,000 chars body, 30 skills per agent).
3. **Edit Skill**: replace the SKILL.md of an existing Skill (the previous text is stored for Undo).
4. **Set flow layout**: activate or deactivate agents and set stages (order, parallel groups), through the existing `set_stages_in`.

Always forbidden (the tool has no way to express them, and the validator rejects them anyway):

- Deleting anything: agents, Skills, chats, files, folders.
- Editing instructions of an **existing** agent, or its provider/model/effort/name.
- Guardrails of any scope, assigned folders, file permissions and approvals, app MCP servers and their secrets, the coordinator's own role, any switch (including this one and auto-run), notification settings.
- Skills with extra files or executable resources (only a plain SKILL.md).
- Doing anything while a flow of that department is unfinished (`flow.locked`).
- Being reached from auto-run or from the inbound MCP: Apply, Undo and Dismiss are user clicks only.

## 4. How a proposal works

1. With the switch on, the coordinator gets one more tool, `propose_config`. With the switch off the tool does not exist in its tool list. The prompt says to use it only when the user explicitly asks to change the team, and to otherwise ask a question or answer.
2. The tool takes a list of typed changes (the four kinds above). It **saves a draft batch and applies nothing**. The app validates each change (names unique and clean, enabled provider, known model for that provider, Skill limits, agent exists, stage references valid, flow not running) and returns errors to the coordinator so it can fix the proposal, like `propose_plan` does today.
3. The batch records a **team revision** (hash of agents, stages and Skill file hashes it touches). If the team changes before Apply, Apply is refused as stale and the user is told to ask again. Nothing is applied from an old proposal.
4. The UI shows a batch card in the coordinator chat (same place as the plan card). Each change is a row with a checkbox and **the full text that would be written** (instructions and Skill bodies are never truncated, so the user reads exactly what an agent will receive). Edited Skills show a before/after diff. A new agent shows provider, model and effort and a mark when they differ from the department's usual ones.
5. **Dependencies between rows**: a Skill row belongs to its agent row, and a stage placement belongs to the agents it places. Unticking an agent unticks what depends on it; the card says so.
6. **Apply** runs in one database transaction plus file steps with rollback, like `apply_in` in advice.rs: if any step fails, created agents go to the restorable trash and the flow is as it was.
7. Dismiss discards the draft. Drafts expire when the team revision changes.

## 5. Undo and log

- **Undo per batch**. Each applied batch stores a snapshot: previous stages, ids of created agents, created Skill names, and the previous SKILL.md text and hash of edited Skills.
- Undo restores the stages, sends created agents to the restorable trash (phase E), moves created Skills to the Skills trash, and puts back edited Skills.
- Guard: Undo is refused (`undoChanged`) if the flow or any touched Skill file differs from what Apply left (hash comparison), and while a flow is unfinished. Nothing is overwritten silently, and the user is told what changed.
- Log: Output panel entries (kind, department, counts; no instructions or Skill text) and a table `config_batches` / `config_changes` with full before/after, kept after Undo. Settings shows a history list per department.
- Storage: plain tables created on demand like `coordinator_advice`, plus one guarded `ALTER TABLE departments ADD COLUMN config_writes` like `auto_run`; no schema version bump, so an older build still opens the database.

## 6. The switch

- `departments.config_writes`, default 0, only meaningful when `coordinator_enabled` is 1. Turning the coordinator off turns it off (same rule as `auto_run`).
- The UI puts it under the coordinator switch with a one-line explanation of what it allows and that every change needs a confirmation.
- With it off: no `propose_config` tool, no batch card, no new code path runs. The PR 45 advice keeps its own Apply/Undo and is unaffected.

## 7. Security and risks

- **Prompt injection**: the coordinator reads agent names, 160 chars of instructions and Skill text, which may come from imported zips or folders. All of that is data. The safeguard is structural: it can only propose typed changes from a closed list, the user sees full written text, and Apply is a click.
- **Cost**: a coordinator-chosen model can raise cost. The preview marks any non-usual model; it can only pick enabled providers' known models.
- **Confusing the user's own work**: edits touch Skills only through a diff the user accepted, with stored previous text. Existing agent instructions are untouchable in this ceiling.
- **Volume**: at most 10 changes per batch and one batch pending per department.

## 8. Phases

**Phase 0: measure before building.** Reuse the redundancy test protocol idea: a small fixture set of requests ("add a reviewer", "split the developer", "I need a translator step") run against the coordinator on Claude and Codex, scoring: valid proposals rate, scope violations (target 0), asking instead of inventing when the request is vague, proposals that duplicate existing agents or Skills. Gate: do not ship Phase 2 until Phase 0 shows acceptable results. This also tells us if the coordinator's view of agents (160 chars) is enough; if not, `propose_config` gets a read tool for an agent's full instructions.

**Phase 1: plumbing, no model.** Switch column and UI, batch tables, typed change model, validator, preview, Apply, Undo, log, all with tests and a fake proposal source (a test hook and a dev-only action). Extract what advice.rs and this share (snapshot, trash on rollback, stage restore) instead of duplicating it.

**Phase 2: flow layout and new agents.** The `propose_config` tool for those two kinds, batch card with checkboxes and dependencies, the model/provider mark.

**Phase 3: Skills.** Create and edit Skills, diff in the preview, hash guard on Undo.

**Phase 4 (not planned, needs a new decision):** editing instructions of existing agents; per-change Undo; coordinator proposing without being asked.

Each phase is its own branch and PR, with tests and with the test steps for the user to verify live.

## 9. Open points

- Confirm the assumption in section 2 (only on explicit user request).
- Whether the history list lives in Settings or only in the coordinator chat.
- Whether Phase 0 should run before Phase 1 or in parallel (it needs no code from Phase 1; recommended in parallel).
