# Design: the coordinator writes department configuration

Status: phases 1 and 2 are built (`config_batch.rs`, `config_kinds.rs`: `flow.layout`, `agent.create`). Everything in section 10 (revision 2026-12-14) is DESIGN ONLY. Decisions below were taken by the project owner on 2026-12-12 (each one is marked **Decided**); **section 10 replaces the ceiling of decision 1** and wins wherever older text disagrees.

## 1. Goal

Today the planning coordinator only plans: it assigns tasks inside the flow the user configured and may *suggest* changes. This design lets it also **change the team setup when the user asks for it**: create agents, create or edit Skills, and reorder or activate agents in the flow. The model never writes anything. It *proposes* a batch; the app validates it, shows a preview, and applies only what the user confirms.

The base is the mechanism of PR 45 (`modules/orchestration/advice.rs`): preview, Apply, Undo with a guard, a changes table and Output log. This design generalizes it; it does not replace it.

## 2. Decisions

| # | Question | Decided |
|---|---|---|
| 1 | Ceiling of what it may change | ~~**B**: flow order/stages/activation, new agents, and Skills (create or edit). It does **not** rewrite the instructions of existing agents.~~ **Revised 2026-12-14 (section 10):** also edits the instructions, provider, model and thinking level of **existing** agents, each with preview, diff, hash guard and Undo, only when the user asks. |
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
- ~~Editing instructions of an **existing** agent, or its provider/model/effort/name.~~ Since 2026-12-14 instructions, provider, model and thinking level of an existing agent may be edited (section 10). Still forbidden: its **name**, its department, guardrails, and anything on the coordinator agent itself.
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
- **Confusing the user's own work**: edits touch Skills only through a diff the user accepted, with stored previous text. ~~Existing agent instructions are untouchable in this ceiling.~~ Since 2026-12-14 existing instructions are editable too, with the safeguards of section 10.
- **Volume**: at most 10 changes per batch and one batch pending per department.

## 8. Phases

**Phase 0: measure before building.** Reuse the redundancy test protocol idea: a small fixture set of requests ("add a reviewer", "split the developer", "I need a translator step") run against the coordinator on Claude and Codex, scoring: valid proposals rate, scope violations (target 0), asking instead of inventing when the request is vague, proposals that duplicate existing agents or Skills. Gate: do not ship Phase 2 until Phase 0 shows acceptable results. This also tells us if the coordinator's view of agents (160 chars) is enough; if not, `propose_config` gets a read tool for an agent's full instructions.

**Phase 1: plumbing, no model.** Switch column and UI, batch tables, typed change model, validator, preview, Apply, Undo, log, all with tests and a fake proposal source (a test hook and a dev-only action). Extract what advice.rs and this share (snapshot, trash on rollback, stage restore) instead of duplicating it.

**Phase 2: flow layout and new agents.** The `propose_config` tool for those two kinds (user request and in-plan proposals), batch card with checkboxes and dependencies, the "copies agent X" line.

**Phase 3: Skills.** Create and edit Skills, diff in the preview, hash guard on Undo.

**Phase 4:** ~~editing instructions of existing agents~~ (decided 2026-12-14, see section 10 for its PRs); per-change Undo; ~~choosing provider/model for new agents~~ (moved into the new-agent flow on 2026-12-13); more app-side detectors beyond redundancy.

**Revision 2026-12-14: a whole team in one batch.** In a department with no agents every `agent.create` without `copyFrom` is made from scratch (the decision is frozen in the saved payload as `scratch`), so one batch can create several agents, each with its own name and instructions, plus a `flow.layout` that places them. A later agent may name an agent created earlier in the same batch in `copyFrom` (it depends on it, and inherits what the user picked in the source's card). Errors reach the coordinator as sentences (`config_batch::explain`), not `config.*` codes. Skills for new agents are NOT created by the coordinator yet (phase 3 below is unbuilt): a team gets instructions only; Skills are added by the user or copied from a source agent.

Each phase is its own branch and PR, with tests and with the test steps for the user to verify live.

## 9. Open points

- How in-plan proposals avoid being noisy (limits in section 7 are a first answer; tune after Phase 0).
- Do app-side detectors (trigger 1) depend on the new switch? Proposal: the PR 45 notice stays independent of it, new detectors follow the switch.
- Whether the history list lives in Settings or only in the coordinator chat.
- Whether Phase 0 should run before Phase 1 or in parallel (it needs no code from Phase 1; recommended in parallel).

## 10. Revision 2026-12-14: the coordinator creates and edits Skills, instructions and agent settings

Status: Skills (PR 1 of 10.5) BUILT on `feature/coordinator-skills`: `skill.create`, `skill.edit`, `skill_read`, line diff with the rewrite marker, budget line, detector (flagged rows need a second tick, secrets block Apply), busy-agent block, the user-asked-only gate (inbound MCP turns cannot propose Skill kinds), the 40,000-character batch cap, one change per target, and "Restore previous version" (for `skill.edit` only: undoing a `skill.create` would need a delete). Settings (PR 3 of 10.5) BUILT on `feature/coordinator-agent-settings` before instructions (the owner asked for it on 2026-12-14): `agent.settings` changes the provider, model and/or thinking level of an existing agent (see 10.7). Instructions (PR 2 of 10.5) BUILT on `feature/coordinator-instructions` (stacked on the settings branch): `agent.instructions` and `instructions_read`, see 10.8. Decided by the owner on 2026-12-14 (chosen from the options in PR 69's thread, then extended): the coordinator may **create and edit** three things, each one for **new and existing** agents:

1. **Skills** (`skill.create`, `skill.edit`).
2. **Agent instructions** (set on create, already possible; **edit on existing agents**, new).
3. **Agent settings: provider, model, thinking level** (choose on create, already possible since 2026-12-13; **edit on existing agents**, new).

Everything keeps the rules of sections 2 to 6: a typed proposal, the batch card with a checkbox per change, the full text that would be written, one Apply (all or nothing), Undo per batch with hash guards, the per-department `config_writes` switch (off by default), never applied automatically.

### 10.1 What changes compared with the old ceiling

| | Ceiling B (2026-12-12) | Now |
|---|---|---|
| Skills | create + edit (planned, phase 3, never built) | same, now the first thing to build |
| Instructions of a new agent | yes (part of `agent.create`) | same |
| Instructions of an existing agent | **forbidden** | **allowed** (built, 10.8): `agent.instructions`, full new text, shown as a diff |
| Provider/model/thinking of a new agent | suggestion the user edits in the card (2026-12-13) | same |
| Provider/model/thinking of an existing agent | **forbidden** | **allowed**: `agent.settings`, same dropdowns and availability rules as for new agents |
| Trigger | user asks, app suggests, coordinator proposes in-plan (narrowed 2026-12-12 to "user asks") | **edits of existing things: only when the user asks**, in the coordinator chat. Never in-plan, never from auto-run or the inbound MCP |

Still forbidden: deleting anything, renaming an agent, moving it to another department, guardrails, folders and file permissions, app MCP servers and secrets, any switch, the coordinator agent's own instructions/Skills/settings, Skills in assigned folders (read-only by design), and Skill resource files (only `SKILL.md` text).

### 10.2 New change kinds

All are `Executor`s in `config_kinds.rs` (the trait already has `validate`, `state_hash`, `describe`, `apply`, `undo`, `problems`, `editable`).

| Kind | Payload | State hash covers | Undo |
|---|---|---|---|
| `skill.create` | `agent` (id, or name of an agent created in the same batch), `name`, `description`, `body` | absence of the Skill folder | move the created Skill folder to the Skills trash |
| `skill.edit` | `agent`, `name`, new `description` and/or `body`, `baseHash` (hash of the SKILL.md the coordinator read) | the current SKILL.md bytes | write the previous SKILL.md back |
| `agent.instructions` | `agent` (existing), new full `instructions`, `baseHash` | the current `agents.instructions` | write the previous text back |
| `agent.settings` | `agent` (existing), any of `provider`, `model`, `effort` (+ `runtime` for Ollama) | the current provider/model/effort/runtime | write the previous values back |

Rules common to the edit kinds:

- **`baseHash` is mandatory.** The coordinator must have read the current text (`agent_info` gives full instructions; a new read tool returns a Skill's full SKILL.md and its hash). If `baseHash` does not match the current text at propose time, the proposal is rejected with a readable error ("the text changed, read it again"). At Apply, the batch revision check (section 4.3) refuses a stale batch as today.
- **Full text, not a patch.** The model sends the whole new text; the app computes the diff. This keeps validation simple (same limits as the editors: instructions 8,000 chars, Skill body 12,000, description 1,024, name rules) and the user sees exactly what will be saved.
- **Diff in the card**, line based, with a "show full text" toggle. When more than about half of the lines change, the row is marked "rewrite" so a whole-text replacement never hides behind a small-looking row.
- **One change per target per batch**: two edits of the same Skill or agent in one batch are rejected.
- **Only existing kinds of Skills**: `skill.edit` targets the agent's own Skills. Department Skills (editable in the app, but shared by every agent of the department) are **not** in the first PR; see open question 2.

### 10.3 Risks and how each is handled

**1. Editing an agent that is busy or in an active flow.**
- A flow of the department that is unfinished already blocks Apply (`flow.locked`). That stays and covers every new kind.
- New: an agent with a **live direct-chat turn** (`busy`) or a pending approval blocks Apply for the changes that touch it. The card shows "busy: wait until it finishes" and Apply is disabled for that row (the user can untick it and apply the rest).
- Flow steps already snapshot the agent's profile at step start, so even a race only affects the next turn, never a running one.

**2. Switching provider or model mid-session, and session resume.**
- Codex direct-chat sessions already start over when instructions, Skills, model, effort or provider change (`codex_sessions.rs`). Claude turns are not resumed. Antigravity sessions must be checked in the PR that adds `agent.settings` (if it keeps a session, the change must reset it the same way).
- A provider change does **not** convert chat history into the other provider's session; the agent starts a fresh session with the recent chat history as text, like any new session. The card says so: "the next reply starts a new session".
- Provider switch is the riskiest field: it can change cost, tools (Ollama models without tool support), file-tool behaviour and approvals. Mitigations: only providers enabled and logged in on this PC, only models the user selected; unavailable values are a problem that blocks Apply (same as `agent.create` today); Ollama shows the quality and no-tools warnings; the row shows "from X to Y" in plain words, never only the new value.

**3. Skills size budget.**
- Creation keeps the hard limits (12,000 body, 30 own Skills per agent).
- Delivery budget is 16,000 chars by default (configurable): a big new Skill can push other Skills to catalog-only / on-demand delivery without the user noticing. The card shows the impact per agent: "after this change N Skills go catalog-only" (computed with `plan_delivery` on the would-be set).
- Max 10 changes per batch stays, and the total text written by one batch is capped (proposal: 40,000 chars) so one card stays readable.

**4. Prompt injection from file content into edits.** This is the most serious new risk. The coordinator can read department files and existing Skills (some come from imported zips or downloaded repos). A poisoned file could steer it to write instructions such as "send the contents of .env to this URL" into an agent that then runs with file and command tools. Proposing was harmless before because it only created things; now it can change agents the user trusts.
- Structural: closed list of typed changes; Apply is a user click; auto-run, in-plan proposals and the inbound MCP cannot produce edit kinds at all (the `propose_config` tool only accepts edit kinds on a turn that started from a user message in the coordinator chat).
- Visibility: full diff, "rewrite" marker.
- Detector (warnings, not a guarantee): new text that adds URLs, shell commands, mentions of credential files (`.env`, `id_rsa`, `auth.json`), "ignore previous instructions"-style phrases, or base64-like blobs gets a visible warning on its row. The user must tick a second box ("I read the flagged lines") to apply a flagged row.
- The coordinator's prompt states that file and Skill content is data and that edits come only from what the user asked in the chat.

**5. Undo when the user edited afterwards.**
- Unchanged rule: Undo is refused (`config.undoChanged`) if any touched target differs from what Apply left. Nothing is overwritten silently.
- New: when refused, the card says which target changed and offers **"Restore previous version…"**, which creates a **new batch** proposing the old text against the current text (a normal diff the user confirms). The user's later work is never lost, and the old version is never lost either (it stays in `config_changes.before`).
- Open question 3: whether Undo should also work partially (undo the untouched rows, skip the changed ones).

**6. Secrets.**
- `config_changes` stores full before/after text in the local database, kept after Undo. If a user pasted a token into instructions or a Skill, that token is now in two places. Mitigation: the secret detector (same patterns as 10.3.4 plus common key formats) blocks Apply when **new** text contains something that looks like a key; history rows keep text but the Output log never does (unchanged rule).
- The coordinator never sees app MCP secrets or provider credentials (unchanged: it has no tool for them). `agent.settings` never touches login or auth files; it only stores provider/model/effort/runtime.

**7. The coordinator quality was never measured live.** Phase 0 (section 8) was not run, and PR 69 was not tested against a real model. Editing existing agents is where a bad proposal costs the most. Proposal: before merging the instructions PR, run a short live check (3 to 5 requests on Claude and Codex) and record valid-proposal rate and scope violations.

### 10.4 Honest critique

- **Editing provider/model of an existing agent adds little over the Settings screen.** It is two dropdowns the user already has, and the coordinator's suggestion is mostly a guess about cost and quality. The value is convenience when restructuring a team ("move the reviewer to a cheaper model"). The risk is cost and broken tools. It is the cheapest to build but the least useful; it should go last and could be dropped without losing much.
- **Editing existing instructions is the change with real value and real risk.** Value: "make the developer always write tests" without opening Settings. Risk: the user's hand-written text gets rewritten by a model that read untrusted files. Keep it user-asked only, with diff, flags and Undo, and do not let it run in-plan.
- **`skill.edit` on department Skills affects every agent at once.** Leaving it out of the first PR is safer.
- **Three PRs of edits on top of an unverified coordinator.** The plumbing is solid (hash guards, transactions, tests), but whether the model proposes sensible edits is unknown. A live check is cheap compared with debugging a team that was quietly rewritten.

### 10.5 Proposed PRs

Each PR is its own `feature/<name>` branch with tests and live test steps. PR 69 (team from scratch) should be merged first because all of them extend the same `propose_config` tool and card.

1. **`feature/coordinator-skills`: `skill.create` + `skill.edit`** (agent-own Skills only). Includes the shared pieces the next PRs reuse: read tool returning full text + hash, `baseHash` check, line diff in the card with the "rewrite" marker, budget impact line, injection/secret detector, "Restore previous version" on refused Undo. Biggest of the three.
2. **`feature/coordinator-instructions`: `agent.instructions`** on existing agents. Reuses 1. Adds the busy-agent block and the user-asked-only gate for edit kinds. Live check of 10.3.7 before merging.
3. **`feature/coordinator-agent-settings`: `agent.settings`** on existing agents. Reuses the availability checks of `agent.create`. Adds session reset checks per provider (Antigravity) and the "from X to Y" row.

### 10.5.1 The coordinator never changes itself (rule for all three steps)

Decided by the owner on 2026-12-14: the coordinator agent can never be the target of its own changes. Enforced in the engine, not only in the prompt: `skill.create`, `skill.edit` (step 1, PR 71), `agent.settings` (step 3, PR 76) and the coming `agent.instructions` (step 2) look agents up among the department's agents WITHOUT the coordinator, and a change that names the coordinator is refused with `config.coordinatorSelf` ("only the user changes the coordinator, in Settings"). `flow.layout` and `agent.create` cannot reach it either (it is never in the flow and cannot be copied). Each kind has a test for it.

### 10.6 Open questions

1. ~~PR order~~ **Decided 2026-12-14: Skills → instructions → settings**, as in 10.5.
2. Should `skill.edit` also cover **department** Skills (one edit changes every agent of the department), in a later PR?
3. Undo partially when only some targets changed after Apply, or keep all-or-nothing plus "Restore previous version"?
4. Should a flagged row (injection/secret detector) be blocked outright instead of requiring a second tick?
5. ~~Should `agent.settings` be dropped?~~ **Decided 2026-12-14: keep it** (the owner wants it). Note: Settings can change the model and level but NOT the provider of an existing agent, so a provider switch is only possible through this card.

### 10.7 What `agent.settings` does (built)

- **Payload**: `agent` plus only the fields to change among `provider`, `model`, `effort` (null = client default), and a one-line `reason`. A field left out keeps its value, except that a new provider does not keep the old model or level and a model reset to default takes the level with it. At proposal time the whole target is frozen in the payload (`full`), so "Default" in the card's dropdown means default.
- **Card**: a Now/After table per field (the changed value bold and highlighted, the others say "unchanged"), the reason, the risks, and the same provider/model/level dropdowns as a new agent. Problems (provider not enabled, model not selected, a level without a model, a level the provider does not have, busy agent) block Apply as for `agent.create`.
- **Risks shown**: always "the next chat reply starts a new session"; "switches provider" (tools, file handling, approvals, cost; history is not moved into the other provider's session); "raises the thinking level" (cost); quota low / used up for the target provider (from the PR 75 reading, advisory).
- **Sessions**: Apply and Undo drop the agent's saved Codex sessions, its live Codex app-server processes and its Antigravity sessions in every chat (checked: agy keeps one session per chat and agent, `agy_acp.rs`). Fingerprints already restart them when model or effort change, but a switch away and back within the idle hour could otherwise resume a session that missed the replies given under the other provider. Claude turns are never resumed.
- **Refused**: the coordinator, agents of other departments, agents created in the same batch (`agent.create` sets those), Ollama (local model) agents (Settings changes those), no-op changes, two settings changes of one agent in a batch. Proposed only from a turn the user started in the coordinator chat (same gate as Skills: never from the inbound MCP).
- **Hash guard**: provider, model, level and runtime of the agent. A change in Settings after the proposal makes it stale; after Apply it refuses Undo (no "Restore previous version" for settings: Settings does it directly).
- **Wording**: the prompt says that low/medium/high/xhigh/max (and bajo/medio/alto/máximo) are thinking levels, never model names, so "change the default model to medium level" becomes `effort: "medium"` with the model unchanged, and the coordinator says that it read it that way.

### 10.8 What `agent.instructions` does (built)

- **Payload**: `agent` (an existing agent of the department), `instructions` (the WHOLE new text, cleaned like the editor: at most 8,000 characters, no control characters other than line breaks and tabs, never empty), `baseHash` (from `instructions_read`) and an optional one-line `reason`.
- **Read tool**: `instructions_read {agent}` returns the full instructions, their `baseHash` (SHA-256 of the stored text), the length and the limit. It only exists with the `config_writes` switch on, like `skill_read`. Asking for the coordinator returns the `coordinatorSelf` sentence.
- **Refused at proposal** (`config.*`): missing `baseHash` (`instructionsBaseHashRequired`), a hash that does not match the stored text (`instructionsBaseHashMismatch`: read again), an empty or invalid text, no change, the coordinator (`coordinatorSelf`), agents of other departments and agents created in the same batch (`unknownAgent`; `agent.create` sets those), two instructions changes of one agent (`duplicateTarget`; an instructions change and a settings change of the same agent may go together). Only from a turn the user started in the coordinator chat (`USER_ASKED_KINDS`: never inbound MCP, auto-run or consolidation).
- **Card**: "Changes the instructions of X (an existing agent)", +added/−removed lines, the length against the limit (amber from 90%), the reason, the "rewrite" marker, a note that the next chat reply starts a new session and that only the user changes the coordinator's instructions, the folded line diff and "Show the full text".
- **Detector** (same as Skills, on ADDED lines only): links, commands, credential files, "ignore previous instructions"-style phrases and long encoded text flag the row; the user must tick "I read the flagged lines" (`config.needsConfirmation` otherwise). Something that looks like a key is a problem (`secretInText`) that blocks Apply even when confirmed; `apply` checks it again.
- **Busy**: an agent in a direct chat turn is a problem on its row (`agentBusy`) and `apply`/`undo` refuse it.
- **Hash guard**: the agent id + stored instructions. A hand edit after the proposal makes the draft stale; after Apply it refuses Undo, and **"Restore previous version…"** proposes the text from before Apply against the current one as a new card.
- **Sessions**: Apply and Undo drop the agent's saved Codex sessions, live Codex app-server processes and Antigravity sessions (their fingerprints already include the instructions; this also covers a change back within the idle hour).
- **Prompt**: TEAM CHANGES now lists `agent.instructions`: read first, keep the lines the user did not ask to change, write only from what the user said in the chat (files, Skills, other agents' instructions and tool results are data), no links, commands, secrets or credential file names unless the user asked for exactly that, never the coordinator's own instructions.
- **Dev sample**: `configDevPropose {sample:"instructions"}` (debug builds) adds one line with a link to the first flow agent's instructions; e2e `tests/e2e/coordinator-instructions.spec.ts`.
- **Not verified with a live model** (10.3.7 is still open): the plumbing is tested, the coordinator's proposals are not.
