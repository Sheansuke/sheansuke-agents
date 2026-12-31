# Changelog

## [Unreleased]

- Delete a department from Settings → Agents, choosing whether to keep its agents in the lobby or delete them too. The confirmation shows what will be removed and blocks deletion during active work.

## [0.2.0-beta.10]

- The Microsoft Store version now asks the Store for updates when it opens, when you bring it back from the tray and from Settings → Check for updates. Installing waits for active work and asks for confirmation in the Store's own dialogs. The notice appears from the first version published after the one that includes this change.

## [0.2.0-beta.9]

- The coordinator can hold a request when something indispensable is missing. Its question stays above the message box, in Tasks and in the queue, and you get a notification. That request does not start until you answer in the chat or cancel it, while other tasks of the department can go on. With planning off, you choose whether a message answers the question or starts a separate request. The question survives a restart, and the plan that follows your answer always waits for your approval, even with automatic start.

- MCP tools can now supervise and configure the office while Sheansuke runs in the background. `get_office_status` gives one compact picture (coordinator, agents, tasks running, paused or waiting for you, and what waits for your answer) without ever calling an enabled agent busy. `get_office_events` lists what changed since the tool's last query with a cursor (a query, not a notification). `list_models` and the new optional `model` and `effort` of `create_agent` let a tool choose a model and thinking level that is compatible, and `propose_set_agent_model` proposes a change for an existing agent that you apply in Tasks → Proposed changes. `get_agent` now includes the skills that apply to the agent. No tool gets new permissions, and nothing about your tasks is sent in an event.

- Desktop notifications now also cover agent and coordinator replies (including questions), plans ready to review, MCP requests received and failed replies while the app is minimized or in the tray, and follow the per-event settings. The settings diagnostics say when a notice was requested from the system but not confirmed.

## [0.2.0-beta.8]

- See the current task and queue beneath the office when space allows, with shortcuts to their full views. Keep the chat composer within the workspace when restoring a saved message height.

## [0.2.0-beta.7]

- Prepare work ahead of time in Tasks → Backlog and run it from Tasks → Queue. A draft (title, description, optional acceptance criteria, reference files and images) starts nothing and uses no quota; **Send to queue** is the explicit step. Each department has one sequential queue that hands the next task to its coordinator when the department is free; the plan still waits for your approval, and any failure, stop or discarded plan pauses the queue until you resume. You can reorder or remove waiting tasks, pause and resume, and choose whether the queue continues when a task finishes or after you review its criteria. Authorized MCP tokens can optionally read, edit or queue drafts (off by default, set per token in Settings → MCP) with retry-safe requests.

- Attach screenshots to a task, or import image files the task already recorded, and link them to acceptance criteria. Thumbnails, an enlarged viewer and provenance show in Acceptance; an image never marks a criterion as met, and linking or removing one makes an earlier review outdated. Optional: nothing runs a browser or a model.

- Keep task headings clear while scrolling, resize the chat panel with its messages, and fit office notices below the controls. Associate Windows folder requests with the active app window when available.

- Manage coordinator switches and command access together for the active department in Settings → Permissions. Coordinator controls remain available in chat and the office.

- Separate agent instructions from coordinator policy, clarify agent menu groups and put MCP token creation first. Review proposed changes in their own Tasks view. Desktop alerts now include pending MCP changes while minimized and enabled foreground alerts. Web notifications include the app icon.

- Review task commits and recorded command results, publish a branch and draft PR with approval, and safely remove merged task worktrees. Track delivery attempts and elapsed time.

- Choose department command permissions in Settings → Permissions → Commands. Ask first is the default.
- Review and edit mixed stages per coordinator plan. Optionally create a local worktree on approval from a selected branch.

- Tasks now shows the Git checkout, branch, and starting commit captured at flow start in a Delivery context tab when available.

- The coordinator can evaluate an existing team against authorized project files and propose minimal configuration changes for review. Department and project selectors now align with the worktree control.

- The Dashboard now shows current work across departments: paused tasks, plans awaiting approval, pending MCP Inbox items and running tasks. Open the existing task detail or Inbox from the list. The view refreshes while open and makes no changes itself.

- MCP clients can now identify a department's coordinator (`list_departments`), follow an accepted request reliably (`planId`), read the coordinator's text answer (`get_coordinator_reply`) and send a follow-up about an existing task (`send_followup`). A follow-up only files an Inbox item: you accept it, the card shows where it will go and when it takes effect (the working step restarts with it, it waits for a step that has not started, or it goes with a retry, or it goes to the coordinator), and the app refuses it if the task changed or finished meanwhile. Nothing is approved or started by it. A follow-up can only be about a request that same tool made, it survives an engine restart without being lost or applied twice, and even a tool in automatic mode cannot get one applied without you.
- Plans can carry acceptance criteria (proposed by the coordinator, edited and approved by you with the plan). A new Acceptance tab in Tasks lists them with the evidence agents linked (files and commands the app recorded) and lets you mark each one met, not met or pending, or prepare a correction request in the chat. Only your review marks a criterion as met; a successful command or an agent's statement never does. Nothing is evaluated automatically and no extra model call is made. Older plans have no criteria. A review stops counting (the criterion goes back to pending, with the reason and the earlier verdict kept in its history) when the criterion's wording or its own evidence changes, for example after a retry; a review made on evidence that changed meanwhile is refused.
- Review current file contents beside the task file list, open files in editors, and follow nested imports when Impact loads.
- Optionally remember selected exact commands across tasks and agents in one department and folder. Revoke them in command activity.

- Tasks now opens a full-width review workspace with an interactive view of direct file imports and a contextual inspector. The text-based search can miss dependencies and does not verify regressions.

- Tasks can open current Git diffs for recorded file paths and inspect recorded commands, exit codes and output for the same flow. Diffs can include later or unrelated edits, and commands are not automatically identified as tests.
- Task details now include a review summary linking to recorded steps and file operations, with undone operations and simulation clearly labeled. Agent-reported tests remain unverified.
- Team changes (configuration batches) are now journaled while they are applied: only one Apply can run, and if the app closes half way the department is locked and a card lets you resume, undo what was applied or leave it as it is. Nothing continues by itself.
- The migration review now warns when a Skill leaves out words of the evidence it cites (a reformulation with the same words is fine), and no longer says "every agent uses the same provider" when the app itself chose the providers.
- A team migration no longer forces the client to invent a provider: when the source names none, the app picks the first enabled one (Claude, Codex, then Antigravity) and shows it as an assumption in the review card.
- Team migration over MCP, last pieces: `migration_verify` (read-only verdict from the real state: match or drift per item, what you left out, what is still manual, never "operational" while a criterion fails), upload in parts for manifests over 64 KiB (`migration_begin`, `migration_put_part`, `migration_commit`), a "created by this migration" label, and a button to remove the empty department an interrupted attempt left behind.
- Apply a reviewed team migration with one click from the review dialog: it creates the department if needed, the coordinator, agents, instructions, Skills and stages in one journaled batch, can be retried without duplicates, and says "saved" rather than "working" until the team is tested. Existing instructions are not overwritten unless you confirm each flagged row.
- Add team-migration previews over MCP (read access): an outside tool can send a migration manifest and you review it as one card in Settings > MCPs. Preview only: nothing is created or applied yet.

## [0.2.0-beta.6]

- Publish a signed test release to verify desktop updates from beta.5.

## [0.2.0-beta.5]

- Improve provider settings, account sign-in guidance and the first-run tour.
- Enable signed desktop update checks and installation for future releases.

## [0.2.0-beta.4]

- Configure macOS release signing and notarization.
- Clarify update availability and report submission messages.

## [0.2.0-beta.3]

- Desktop builds with update signing configured can check for new releases, postpone installation and verify updates before restarting.
- Coordinator settings distinguish department policies from the global default and show guidance alongside planning options.
- The office now adapts a remembered scene height to smaller windows so the resize handle stays reachable.

- **Send reviewed beta reports from the app:** prepare a report in Help, review its fields and technical diagnostics, and confirm before sending it to the private Notion database through the Cloudflare Worker. Diagnostic redaction is best effort; inspect the contents before submitting. The web form remains available.

## [0.2.0-beta.1] — 2026-12-15

### A team of agents you can shape around the work

Bring agents with their own roles, instructions, and skills into departments you can adapt. Choose who takes part and how they collaborate, then keep the setup ready for the next task.

- **Build and reuse your team:** move agents between departments or make independent copies for another role or project.
- **Coordinate the work:** ask the coordinator for a plan, then review the flow and use a chain, stages, or parallel work.
- **Let the coordinator adjust the team (optional, off by default):** ask it in chat to reorder or activate agents, set parallel stages, add agents (in an empty department, a whole team with their instructions in one proposal), create and edit agents' own Skills (shown as a diff, with warnings on links, commands and secrets), change an existing agent's provider, model or thinking level (shown as now/after, with a warning when it switches provider or raises cost), or rewrite an existing agent's instructions (shown as a diff; flagged lines need a second tick, and the coordinator's own instructions stay yours to change in Settings); the coordinator suggests a provider for each new agent with a one-line reason, and sees each provider's last read plan quota so it avoids one that has run out (advisory; unknown when the app could not read it); you review, edit provider, model and thinking level, apply, and then undo the batch or accept it to close its card.
- **See the coordinator working:** while it answers, plans or prepares a configuration proposal, the status line above the composer says what it is doing (looking at the team, reading a Skill or an agent's instructions, drafting the plan or the proposal) with the time it has been working, and the general chat shows it working until its reply or card arrives.
- **Notifications on by default, with sound:** in the desktop app, notifications and a short distinct sound (flow finished, flow or step failed, needs your approval; never per step) are on from the first launch, also while the window is in the tray. Anything you already saved is kept; the browser still starts with them off. Sound has its own switch in Settings › Notifications.
- **Start from another conversation:** use Sheansuke Agents' local MCP from Codex to create a department and agents, assign instructions and skills, and send work to that team. Codex is the external client verified by the owner.
- **Pick up where the app closed:** if the app is closed while a flow runs (quit, crash or power loss), the interrupted steps continue by themselves 15 seconds after it opens, with a notice and a Cancel button; the step is told to check what it already wrote. Steps that ran a terminal command or were already resumed three times wait for your decision instead.
- **See work in context:** follow plans and flows in Tasks, review recorded activity in Output, and inspect project files, Git changes, and user-managed worktrees.
- **Shape your workspace:** select a light, dark, or system theme; use the available height in the office; resize the Tasks and Files panels; and create agents without an internal form scrollbar.
- **Keep control of file changes:** review approvals and use Undo within its documented scope.
- **Run an agent on a local model:** choose Ollama when creating an agent, pick Claude Code or Codex CLI as the platform and one of your installed Ollama models from a list (with a Refresh button and clear messages when Ollama is off or has no models). The agent does not need the Claude Code or Codex provider enabled. It runs on your computer without a provider sign-in; quality depends on the model, and offline use is not verified yet.
- **See provider limits and recorded activity:** open the Dashboard from the sidebar for each provider's plan limits (percent remaining, window and reset time when reported) and a summary of requests, failures and reported tokens recorded by the app, with filters by period, provider, model and agent. Pick a department to see only its activity and a per-agent list (requests, failures, tokens per provider, average duration); plan limits stay account-wide. It states what the record does not cover and never shows unknown values as 0% or 100%.
- **Find your way around:** follow the optional first-run tour and replay it from Settings → General → Help.

### Beta notes

- Windows and macOS have been tested; Linux has not. Not every provider and feature combination has been verified.
- Sheansuke Agents runs on your computer and uses provider programs and accounts you configure. Provider limits and terms still apply.
- The Windows installer is unsigned; see [Install](README.md#install) for the SmartScreen note and [Features](FEATURES.md) for capability boundaries.
