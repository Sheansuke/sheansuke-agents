# Autonomous modes (design only)

Status: DESIGN. Nothing is built. Branch for the doc: `docs/autonomous-modes`; build would go on `feature/autonomous-modes`, PR to main.

## 1. Goal
Sending an agentic instruction should not mean babysitting it. Two modes, both **off by default**, both chosen by the user, neither tied to the token's read/write level:

1. **Auto-accept MCP proposals** – what an outside tool sends through the inbound MCP applies on arrival, without pressing Accept/Apply in the app.
2. **Coordinator runs its plan without approval** – the coordinator still drafts the plan and it stays visible in Tasks, but the flow starts at once. Works for instructions typed in the app and for ones that came by MCP.

Motivating case: an assistant with access to the user's Notion says "create a viral-video department with 3 agents and a coordinator", and the MCP builds it and sends the first task, hands-off.

## 2. What happens today (verified in code, main @ 6bcdd72)
| Step | Today | Where |
|---|---|---|
| `create_department`, `create_agent` | Applied at once (they create EMPTY things: no instructions, inactive in the flow), limited by the token's cooldown (default 120 s) and burst (10 departments, 30 agents) | `inbound-mcp/config.rs` `create_*` |
| `propose_set_instructions`, `propose_add_skill`, `propose_set_flow`, `propose_move_agent`, `propose_set_coordinator` | Saved as a **pending proposal**; the user presses Apply in the app. Apply checks the proposal is not stale (hash of what it was based on) | `config.rs` `apply_proposal`, action `applyProposal` |
| `submit_task` | **Pending Inbox item**; refused if the department's coordinator is off. Accept sends the text to the coordinator's planning as if typed | `server.rs` actions `accept` / `reject`, `accept_via` |
| Plan | Coordinator's `propose_plan` only saves a **draft**; the user approves in the plan card (`planApprove` → `approve()` creates the flow and starts the driver) | `orchestration/coordinator.rs`, `plan_store::approve_in` |
| File and delete safety | Independent gate: free inside the department folder and assigned folders; approval card for outside paths, sensitive files, deletes go to trash | `agent-files` |
| What MCP can never do (by design) | Assign folders or paths, change approval policy, MCP servers/secrets, provider logins, delete anything, start or stop flows | header of `config.rs` |

So with the motivating case today the user would press: Apply (coordinator), Apply (flow), Apply (instructions x N), Accept (task), Approve (plan). Five-plus clicks.

## 3. Mode 1: Auto-accept MCP proposals
**Effect.** When a proposal or Inbox item arrives, the app applies/accepts it immediately by calling the same `apply_proposal` / `accept` code the buttons call. Nothing new executes; stale checks, cooldown, burst and size limits stay.

**Scope (what it covers).** All five proposal kinds + Inbox items. It does not change `create_*` (already immediate).

**Rules that stay even with the mode on (the guardrail agreed with the user).**
- Deletes and file permissions are untouched: agents still ask for anything outside the department's assigned folders, and deletes still go to trash with confirmation. MCP cannot widen folders anyway.
- One at a time: an Inbox item is auto-accepted only when the department is idle (no planning running, no unfinished flow). The rest wait in the Inbox in order. This prevents 50 queued tasks from chaining into 50 flows.
- Failures (stale, flow locked, coordinator off, provider disabled) leave the item/proposal visible with its reason, never retried silently.
- A hard stop: turning the mode off applies to everything that arrives afterward; anything already pending stays pending.

**Where it lives (decision needed, see §6).** Recommended: a switch on each token in Settings > MCP ("Auto-accept what this tool sends"), because the token is already the unit that is named, revocable and shown in logs. Alternative: one global switch.

**Warning text (shown when turning it on).**
> This tool will be able to change your agents' instructions, skills and flow, and start planning, without asking you. Your file rules still apply: anything outside the department's folders and every delete still asks. Anyone who holds this token can do this, so keep it private.

## 4. Mode 2: Coordinator runs the plan without approval
**Effect.** After the coordinator saves a draft (`propose_plan`) at the end of its planning turn, the app calls the same `approve()` the card button calls. The plan is still written, shown in Tasks and in the plan file; only the waiting is skipped.

**Where it lives.** Per department, next to the existing coordinator on/off switch (a new column on `departments`, default off; schema version bump at build time). Recommended over global because cost and risk differ by department. Requires the coordinator to be on.

**Rules.**
- Fires only for the draft produced by that planning turn, once. If the coordinator asks a question instead of drafting, nothing runs and the chat waits as today.
- If approval would be refused (layout changed, no active agents, provider disabled, a flow already unfinished), the draft stays as a normal draft with the reason on the card.
- Spending guard: at most N auto-started flows per department per hour (proposal: 5). Past it, drafts wait for a click. N is visible in the settings.
- Pauses inside the flow (file approval, failure, empty-step pause) still stop and ask exactly as now.

**Warning text.**
> The coordinator will start work as soon as it has a plan, without waiting for you. You can still read the plan in Tasks and press Stop at any time. An unreviewed plan can use a lot of tokens on your subscription or API, and agents may create or change files in this department's folders.

## 5. Visibility, audit and Stop
- **Badge:** while any auto mode is on, the existing MCP header indicator turns amber with "Auto"; the department scene shows a chip "Runs without approval" when mode 2 is on there. Clicking either opens a small menu: **Stop current flow**, **Turn off**.
- **Audit:** every automatic action is an Output-log event (same `agent_output` events the buttons already produce, with an "auto" flag): `inbound.autoAccepted`, `inbound.autoApplied`, `plan.autoApproved`, with caller name and department. Tasks cards and Inbox history show "via codex-laptop · automatic". (Not verified: whether the persistent `inbound_log` table should also record it; decide at build.)
- **Stop:** uses the existing flow Stop (Tasks card and `flow stop` action). Turning a mode off does NOT kill a running flow; Stop does. Revoking the token stops any further automatic acceptance from it at once.
- **No hidden actions:** an automatic action must look different from a manual one in logs and history.

## 6. Open choice
Mode 1 scope: per token (recommended) or one global switch. Everything else above is proposed as default (both off; mode 2 per department; one-at-a-time; hourly cap).

## 7. Not verified
- Whether approval via `approve()` can be called safely from the planning task end without the UI (the code path is the same function, but no test calls it from the engine side yet).
- Real token cost of unreviewed plans; the hourly cap of 5 is a guess to tune.
- No test with ChatGPT/Notion as the caller; only Codex and Claude Code are tested clients, so promo wording should not claim others.

## 8. Phases if approved
1. Mode 2 (small: one column, one call after the planning turn, chip, tests).
2. Mode 1 for proposals and Inbox with idle-only rule, badge and audit events.
3. Hourly cap and Stop menu polish.
