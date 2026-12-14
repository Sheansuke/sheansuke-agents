# Design: the coordinator writes department configuration

Status: DESIGN ONLY. Nothing here is built. Decisions below were taken by the project owner on 2026-12-12 (each one is marked **Decided**).

## 1. Goal

Today the planning coordinator only plans: it assigns tasks inside the flow the user configured and may *suggest* changes. This design lets it also **change the team setup when the user asks for it**: create agents, create or edit Skills, and reorder or activate agents in the flow. The model never writes anything. It *proposes* a batch; the app validates it, shows a preview, and applies only what the user confirms.

The base is the mechanism of PR 45 (`modules/orchestration/advice.rs`): preview, Apply, Undo with a guard, a changes table and Output log. This design generalizes it; it does not replace it.

## 2. Decisions

| # | Question | Decided |
|---|---|---|
| 1 | Ceiling of what it may change | **B**: flow order/stages/activation, new agents, and Skills (create or edit). It does **not** rewrite the instructions of existing agents. |
| 2 | Configuration of a new agent | **Copied from an existing agent** (revised 2026-12-12, replaces the earlier "may propose provider/model"). The coordinator picks which agent to copy; provider, model, effort and guardrails come from that agent. It only chooses name, instructions and Skills. **Revised again 2026-12-13: see "Revision 2026-12-13" below.** |
| 3 | How permission is requested | **One batch card with a checkbox per change**. The user unticks what they don't want; one Apply executes the ticked changes, all or nothing. |
| 4 | Undo and log | **Undo per batch**, refused if something changed afterwards (as in PR 45). Log in the Output panel plus a table with full before/after. |
| 5 | Switch | **A second switch**, per department, under the coordinator switch, **off by default**: "Allow the coordinator to propose configuration". The planner keeps working exactly as today with it off. |

Also fixed by earlier decisions: never deletes, never automatic, explicit confirmation every time, the app must work well without it, guardrails are edited only in the app (never by an inbound MCP), and the coordinator's quality is measured before more is piled on it.

**Revision 2026-12-13: new agents may also be created fresh, with provider, model and thinking level.** This amends decision 2 and the matching bullets in sections 3, 7 and 8 (Phase 4). Rules agreed by the owner:

- The preview card shows provider, model and thinking level as **editable dropdowns** for each new agent.
- The coordinator only **suggests** values. If nothing is chosen, the default is the original behaviour: copy an existing agent of the department (or the app default).
- Only providers and models **actually available on the user's PC** (installed and logged in) are offered. A suggestion that is not available is flagged and **blocks Apply** until the user picks another.
- The final choice is always the user's.
- Ollama models show the same quality warning as elsewhere ("quality depends on the local model"), plus a warning when the model does not support tools.
- Risks this guards against: the coordinator picking only the most expensive model, or a local model without tool support leaving the agent unable to work. Both are why the choice stays visible and editable.
- Not urgent: it lands with the first real change kind (flow and new agents, Phase 2).

**Triggers (revised 2026-12-12).** Changing configuration is the coordinator's main function; the triggers are only the occasions on which it is used. There are three, and all of them end in the same preview and explicit confirmation:

1. **The app suggests** (initiative of the app, no model involved), like the redundancy notice of PR 45. Further detectors can reuse it.
2. **The coordinator proposes at that moment, during planning**, when the request in front of it needs a team change (for example the plan needs a step no active agent covers). The batch card appears next to the plan card.
3. **The user asks directly** in the coordinator chat ("add a reviewer after the developer").

"Never automatic" means never **applied** without the user's confirmation. Proposing may be unprompted; writing never is. Auto-run and the inbound MCP still cannot reach Apply, Undo or Dismiss.

## 3. What it can and cannot do

Allowed, as *proposed changes* in a batch:

1. **Create agent** as a copy of an existing agent of the department: the change names the source agent, plus new name, instructions and Skills. Provider, model, effort and guardrails come from the source (the same path as `duplicate_agent_with_skills_in`). It is inactive until the batch also places it in the flow.
2. **Create Skill** on an agent (new SKILL.md only; name, description, body under the existing limits: 12,000 chars body, 30 skills per agent).
3. **Edit Skill**: replace the SKILL.md of an existing Skill (the previous text is stored for Undo).
4. **Set flow layout**: activate or deactivate agents and set stages (order, parallel groups), through the existing `set_stages_in`.

Always forbidden (the tool has no way to express them, and the validator rejects them anyway):

- Deleting anything: agents, Skills, chats, files, folders.
- Editing instructions of an **existing** agent, or its provider/model/effort/name. (Choosing provider/model/thinking for a **new** agent is allowed as a suggestion the user can edit, per the 2026-12-13 revision above.)
- Guardrails of any scope, assigned folders, file permissions and approvals, app MCP servers and their secrets, the coordinator's own role, any switch (including this one and auto-run), notification settings.
- Skills with extra files or executable resources (only a plain SKILL.md).
- Doing anything while a flow of that department is unfinished (`flow.locked`).
- Being reached from auto-run or from the inbound MCP: Apply, Undo and Dismiss are user clicks only.

## 4. How a proposal works

1. With the switch on, the coordinator gets one more tool, `propose_config`. With the switch off the tool does not exist in its tool list. The prompt says to use it when the user asks for a team change or when the plan in front of it cannot be done well with the current team, and never to apply anything: it can only leave a draft.
2. The tool takes a list of typed changes (the four kinds above). It **saves a draft batch and applies nothing**. The app validates each change (names unique and clean, enabled provider, known model for that provider, Skill limits, agent exists, stage references valid, flow not running) and returns errors to the coordinator so it can fix the proposal, like `propose_plan` does today.
3. The batch records a **team revision** (hash of agents, stages and Skill file hashes it touches). If the team changes before Apply, Apply is refused as stale and the user is told to ask again. Nothing is applied from an old proposal.
4. The UI shows a batch card in the coordinator chat (same place as the plan card). Each change is a row with a checkbox and **the full text that would be written** (instructions and Skill bodies are never truncated, so the user reads exactly what an agent will receive). Edited Skills show a before/after diff. A new agent shows which agent it copies and the provider, model and effort inherited from it.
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
- **Cost**: by default a new agent costs what its source agent costs, and the preview says which agent is copied. *(Revised 2026-12-13)* If the coordinator suggests another provider or model, the preview shows it in an editable dropdown, offers only what is available on the PC, and the user decides.
- **Unprompted proposals**: since the coordinator may propose during planning, a user could get batch cards they did not ask for. Limit: one pending batch per department, and a dismissed proposal is not repeated for the same request.
- **Confusing the user's own work**: edits touch Skills only through a diff the user accepted, with stored previous text. Existing agent instructions are untouchable in this ceiling.
- **Volume**: at most 10 changes per batch and one batch pending per department.

## 8. Phases

**Phase 0: measure before building.** Reuse the redundancy test protocol idea: a small fixture set of requests ("add a reviewer", "split the developer", "I need a translator step") run against the coordinator on Claude and Codex, scoring: valid proposals rate, scope violations (target 0), asking instead of inventing when the request is vague, proposals that duplicate existing agents or Skills. Gate: do not ship Phase 2 until Phase 0 shows acceptable results. This also tells us if the coordinator's view of agents (160 chars) is enough; if not, `propose_config` gets a read tool for an agent's full instructions.

**Phase 1: plumbing, no model.** Switch column and UI, batch tables, typed change model, validator, preview, Apply, Undo, log, all with tests and a fake proposal source (a test hook and a dev-only action). Extract what advice.rs and this share (snapshot, trash on rollback, stage restore) instead of duplicating it.

**Phase 2: flow layout and new agents.** The `propose_config` tool for those two kinds (user request and in-plan proposals), batch card with checkboxes and dependencies, the "copies agent X" line.

**Phase 3: Skills.** Create and edit Skills, diff in the preview, hash guard on Undo.

**Phase 4 (not planned, needs a new decision):** editing instructions of existing agents; per-change Undo; ~~choosing provider/model for new agents~~ (moved into the new-agent flow on 2026-12-13); more app-side detectors beyond redundancy.

**Revision 2026-12-14: a whole team in one batch.** In a department with no agents every `agent.create` without `copyFrom` is made from scratch (the decision is frozen in the saved payload as `scratch`), so one batch can create several agents, each with its own name and instructions, plus a `flow.layout` that places them. A later agent may name an agent created earlier in the same batch in `copyFrom` (it depends on it, and inherits what the user picked in the source's card). Errors reach the coordinator as sentences (`config_batch::explain`), not `config.*` codes. Skills for new agents are NOT created by the coordinator yet (phase 3 below is unbuilt): a team gets instructions only; Skills are added by the user or copied from a source agent.

Each phase is its own branch and PR, with tests and with the test steps for the user to verify live.

## 9. Open points

- How in-plan proposals avoid being noisy (limits in section 7 are a first answer; tune after Phase 0).
- Do app-side detectors (trigger 1) depend on the new switch? Proposal: the PR 45 notice stays independent of it, new detectors follow the switch.
- Whether the history list lives in Settings or only in the coordinator chat.
- Whether Phase 0 should run before Phase 1 or in parallel (it needs no code from Phase 1; recommended in parallel).
