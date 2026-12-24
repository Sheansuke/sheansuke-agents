<a id="top"></a>

<div align="center">

<img width="128" alt="Sheansuke Agents app icon" src="assets/brand/app-icon-1024.png" />

<h1>Sheansuke Agents</h1>

<p>Created by <a href="https://github.com/Sheansuke">Jean Suero (Sheansuke)</a></p>

<p><strong>Your team of AI agents, organized your way.</strong></p>

<p>
<img src="https://img.shields.io/badge/status-MVP-D68265?style=for-the-badge&labelColor=1B2A2E" alt="Status: MVP">
<img src="https://img.shields.io/github/last-commit/Sheansuke/sheansuke-agents/main?style=for-the-badge&label=last%20update&color=4F998B&labelColor=1B2A2E" alt="Last update on main">
<img src="https://img.shields.io/badge/Windows-verified-4F998B?style=for-the-badge&labelColor=1B2A2E" alt="Windows: verified">
<img src="https://img.shields.io/badge/macOS-verified-4F998B?style=for-the-badge&labelColor=1B2A2E" alt="macOS: verified">
<img src="https://img.shields.io/badge/Linux-unverified-8A8F98?style=for-the-badge&labelColor=1B2A2E" alt="Linux: unverified">
<img src="https://img.shields.io/badge/Rust%20%C2%B7%20Tauri%20%C2%B7%20React-4C6FB8?style=for-the-badge&labelColor=1B2A2E" alt="Rust, Tauri, React">
<a href="LICENSE"><img src="https://img.shields.io/badge/Apache--2.0-D3C0F5?style=for-the-badge&labelColor=1B2A2E" alt="License: Apache 2.0"></a>
</p>

<p>
<a href="README.es.md"><strong>Español</strong></a> &bull;
<a href="#install"><strong>Install</strong></a> &bull;
<a href="#features"><strong>Features</strong></a> &bull;
<a href="FEATURES.md"><strong>Feature guide</strong></a> &bull;
<a href="CHANGELOG.md"><strong>Changelog</strong></a> &bull;
<a href="docs/FAQ.md"><strong>FAQ</strong></a> &bull;
<a href="docs/TERMS.md"><strong>Terms</strong></a> &bull;
<a href="#report-a-bug"><strong>Report a bug</strong></a>
</p>

<br/>

<p>
Create agents with their own roles, instructions and skills. Organize them into departments, choose who takes part and
coordinate their work from a visual office. Talk to an agent directly or describe your goal to the coordinator
and review its proposed plan. <strong>Your team, your projects, your way of working.</strong>
</p>

</div>

> **MVP in active development.** Features are still being tested and refined; community feedback and bug reports help guide improvements.
> Windows and macOS have been tested; Linux has not yet been tested. Not every feature or provider combination has been verified.
> The Windows installer is **not code-signed**, so Windows SmartScreen will warn you (see [Install](#install)).
> **Keep backups of the folders you give to agents.**

---

## A flexible team for every task

- **Coordinate by talking.** Describe your goal to the coordinator, review and adjust its proposed plan, and approve it to start the flow.
- **Choose who takes part.** Activate only the agents you need and organize their work in a chain, in stages or in parallel. The visual office shows their turns and activity.
- **Define your agents and reuse them.** Give each agent its own instructions and skills; move it between departments, switch it to another provider without rebuilding its setup, or create an independent copy for another project.
- **Work with your project's context.** Each department brings together its team, conversations and folders. Talk to an agent privately or mention it in the general chat.
- **Use your own accounts.** The app runs compatible provider clients on your computer using your existing sessions.
- **No app telemetry.** A code review of v0.1.0 found no analytics or crash reporting from Sheansuke Agents (not a network-capture audit). Connected providers and MCP servers follow their own policies; see [Security](SECURITY.md).
- **Stay in control of your files.** The app requests approval for operations outside allowed folders and certain sensitive access; it provides a trash and recovery of previous versions, as described in [Features](#features).

For example: with four agents in a department, activate only the architect and reviewer. Describe the goal to the
coordinator, review its proposal and see how the work is organized. When you need that role in another project,
move the agent or duplicate it and adapt the copy.

## Your own subscriptions

Sheansuke Agents has no models of its own and sells no AI access. It drives the official **Claude Code**, **Codex** and
**Antigravity** programs on your computer, signed in with **your own accounts**, so your agents run on the plans you
already pay for. Each user is responsible for their own accounts, plan limits and for following each provider's terms;
providers may limit, change or forbid automated or third-party use of their products, and the project cannot promise
they will not. The app never asks for API keys and removes API-key variables from the programs it starts. See the
[FAQ](docs/FAQ.md) and the [Terms of Use](docs/TERMS.md) (Spanish: [preguntas frecuentes](docs/FAQ.es.md),
[términos](docs/TERMS.es.md)).

## Features

See the [feature guide](FEATURES.md) for a concise overview of capabilities and their boundaries.

### Departments as workspaces

A **department** is a workspace with its own folder (`resources/`, `outputs/`, skills), its own agents, chats and
history. Assign extra folders of your real projects to a department: agents work there without copying anything.
Agents you have not placed yet wait in the lobby, and can be moved or duplicated between departments. Copies are
independent, so you can adapt them without changing the original agent.

### Agents with roles

Each agent has a provider (Claude, Codex or Antigravity), a name, a default model and **instructions** that define its
role (you can drop a `.md` file into the instructions box). Give agents **skills** (per agent or shared by the
department; `.zip` import by drag and drop) and connect **MCP servers** you configure yourself.

**Guardrails** are short always/never rules kept as a checklist, per department and per agent (for example "don't touch
tests", "always use TypeScript"). They are added at the end of every turn, the department's first and winning on
conflict, and the planning coordinator sees them too. In this first version they are guidance for the model, not controls
the app enforces, and they are edited only in the app (no outside MCP tool can change them). The panel shows how many
characters they add to every turn.

### Chat with `#` references and attachments

Talk to an agent in its private chat, or address agents with `@name` in the general chat. The general chat carries recent
shared context for agents you address and the coordinator. Write `#` to point at a file or folder of the department.
Attach files with the **+** button or by dragging them onto the chat:

- images (PNG, JPEG, GIF, WebP) go to the agent as real images; big ones are shrunk automatically for the model and the original is untouched;
- PDF, Word, PowerPoint, Excel and OpenDocument files are read locally and the text goes to the agent;
- everything else, videos included, travels as a path with a note that the agent cannot open it. There is no size limit; large files are copied in chunks with a progress bar.

### Flows, parallel stages and the coordinator

Put agents in an order to run a **flow**: each step hands its result to the next, and agents can ask for your approval
in the middle. Stages can run **in parallel**. A department can have a **coordinator** that reads your request, proposes
a plan (stages and tasks) and, once you edit and approve it, turns it into a flow.

In Settings → Coordinator, choose a global default policy or set a policy for an individual department. Adjust how the coordinator asks questions, handles simple requests and uses the team. Preview the full prompt and restore the default when needed. The app's protected rules remain in force.

The office adapts to the available window height. Drag the handle below the scene to resize it, or press Home while it is focused to reset its size.

### You stay in control

- **File approvals:** agents can freely use the department's folders; anything outside them, sensitive files (keys, `.env`) and links wait for your approval on a card. Antigravity's native shell execution is blocked; to propose a non-interactive command, it must use the app's `run_command` tool, which asks for approval on a card. Deleted files go to a trash you can restore from, and the previous version of a replaced file is kept.
- **Undo:** restore file changes per response, flow or flow step. This covers the app's file tools, not shell commands, MCP tools or Antigravity's own file tools.
- **Git changes:** inspect repository status and diffs. The Worktrees tab lets you manage and select project worktrees; it does not create a separate worktree automatically for every task or agent. Sheansuke Agents does not stage or commit changes.
- **Agent commands:** an agent can request a non-interactive command through the app's approval flow. Approved commands run with your operating-system permissions and are not sandboxed; they are outside the file approval and Undo protections.
- **File explorer** sidebar, a bottom **terminal and Output panel**, and the pixel-art office scene that shows who is working.
- **Notifications** (off by default) when a reply, a flow result or an approval needs you, with a diagnostic in Settings.
- English and Spanish interface.

The integrated terminal is for you; agent-requested commands use a separate approval flow.

### Let other tools hand work to a department (optional, off by default)

Settings → MCPs → **Let other tools connect** starts a local MCP server on `127.0.0.1` (default port 4391, path `/mcp`) so a
tool on the same computer, such as Codex or Claude Code, can leave a request for a department's coordinator. It is off until
you switch it on, and every caller needs a **token** that you create in the app. The app stores only a SHA-256 hash of each
token and shows the token itself once.

Each token has a scope you choose when you create it:

- **One department** (the default, and what every token created before scopes existed is): it can only submit to that
  department and never sees the names of your other departments. Asking for another department is refused.
- **All departments** (opt-in, clearly labelled in the token list): it can list your departments (id and name) and choose
  which one a request goes to. An agent is told to suggest the department to you and submit only after you confirm.

What the server exposes, and nothing more:

| Tool | Type | What it can do | What it cannot do |
| --- | --- | --- | --- |
| `list_departments` | Read | Lists the departments the token may submit to (id and name only). A one-department token sees only its own. | Show anything else about departments, or any department outside the token's reach. |
| `submit_task` | **Write** (the only one) | Leaves a **pending** request in the Inbox of the chosen department. | Run anything. Nothing starts until you accept the item in the app and then approve the coordinator's plan. |
| `list_tasks` | Read | Lists the status of the token's department's tasks and the requests that same token left. An all-departments token lists only its own requests. | Read chats, agent outputs or files. |
| `get_task_status` | Read | Status of a task of the department or of the token's own request: steps, the summary and error the agents reported, and the paths of files they changed. | Read the contents of your files or chats, or retry or stop anything. |
| `get_plan` | Read | Returns a task's plan and its `plan.md` as the app wrote it. | Edit or approve it (editing the file has no effect). |
| `get_office_status` | Read | One compact picture of what the token may see: coordinator and planning, agents (what is configured, and `running`, `waitingApproval`, `idle` or `unknown` only when the app can confirm it), tasks that are running, paused or waiting for your decision, and what waits for your answer. | Show other tasks to an all-departments token (it sees only its own work), or treat "enabled" as "working". |
| `get_office_events` | Read | What changed since the tool's last query, with a cursor: its own requests, plans, flows, pending approvals and (with configuration access) changes to agents. Identities, types and times only. | Push anything: it is a query, not a subscription. It keeps the newest 5,000 events or 30 days and carries no task text. |

With the default access (**tasks only**), no tool can run an agent, approve a plan, stop or retry a task, read your files,
chats or agent outputs, or edit anything.
Text that arrives through the Inbox comes from another tool, not from you: you read it and decide. Each token is limited to
10 submissions per minute, a department holds at most 50 pending items, and every call is recorded in the app's activity
list with the token's name (never its value or the request text). The connection examples shown when you create a token
follow each client's own `mcp add` help and were not tested end to end with every client version.

#### Optional: access to agents and departments (off unless you choose it per token)

When you create a token (or later, in its settings) you can give it **read** or **write** access to agents and departments.
Tools added for those tokens only: `list_agents` (compact: provider, model, thinking level, role, flow place), `get_agent` (adds the instructions and the
skills that apply to the agent: its own and the department's shared ones, with the app's precedence), `get_flow`, `get_coordinator`, `get_proposal_status`,
`list_models` (a provider's models and the thinking level each one offers, from its official client and marked with what you selected in Settings) (read);
`create_department` (all-departments tokens only) and `create_agent`, which can also take an optional `model` and `effort` (write); `propose_set_instructions`,
`propose_add_skill`, `propose_set_flow`, `propose_set_coordinator` (assign, replace or remove the department's coordinator, and switch planning on or off),
`propose_set_agent_model` (the model and thinking level of an agent that already exists) and `propose_move_agent` (write).

- **Creating is direct but empty.** A new department or agent has no instructions, no skills and no extra folders, and a new
  agent stays out of the flow. Per-token limits are **Off by default** and you can turn them on in the token's settings: a
  **cooldown** after a **burst** (departments and agents in a row), calls per minute and pending proposals. Only fixed safety
  ceilings against runaway loops always apply: 300 calls a minute and 500 pending proposals per token, and 100 tool-created
  agents per department and 100 tool-created departments.
- **Anything that steers an agent is a proposal.** Instructions, skills (a `SKILL.md` only, no files or scripts), the flow
  order, an existing agent's model and thinking level, and moving an agent wait in **Tasks → Proposed changes**, where you see the full text and press Apply or Reject.
  If the target changed since the proposal, Apply refuses it as stale. Pending proposals per token are limited only if you set a limit (or by the safety ceiling).
- **Model and thinking level are checked, never replaced.** A model you did not select in Settings, one the provider's client does not list, or a level the
  model does not offer is refused with what is allowed; nothing is swapped silently. If the client cannot be asked, the answer says the choice was not verified.
- **Never available:** folder assignment, approval or file rules, MCP servers and secrets, provider paths, deleting anything,
  the app-wide default model, an existing agent's provider, tokens, starting or stopping flows.

## Install

Desktop builds from beta.5 can check for signed updates in Settings and at startup. Install beta.5 or newer manually from [Releases](https://github.com/Sheansuke/sheansuke-agents/releases) to enable future updates. Debian and web installations update manually. See [update signing setup](scripts/UPDATER.md) for maintainer instructions.

You do not need Node.js, npm or Rust to use the app. Those are only for [developers](#for-developers).

### 1. Install a provider program and sign in

You need at least one of these installed **and signed in** (follow each provider's own instructions to install them).
Check them in a terminal:

| Provider | Check | Sign in |
| --- | --- | --- |
| Claude Code | `claude --version` | run `claude` once and sign in |
| Codex | `codex --version` | press **Sign in** under Settings › Providers › Codex (the app keeps its own Codex sign-in; it never uses your terminal's `~/.codex` login) |
| Antigravity | `agy --version` | run `agy` and sign in, or press **Sign in** under Settings › Providers › Antigravity |

The app needs them on your `PATH`; if it cannot find one, set its full path under Settings › Providers.

### 2. Download the app

Go to this repository's [**Releases**](https://github.com/Sheansuke/sheansuke-agents/releases) page and download the file for your system:

| System | File | Status |
| --- | --- | --- |
| Windows 10/11 (64-bit) | `Sheansuke Agents_<version>_x64-setup.exe` (GitHub may show spaces as dots) | **Verified** |
| macOS (Apple Silicon only) | `Sheansuke Agents_<version>_aarch64.dmg` | **Verified** (not signed or notarized) |
| Linux | `.AppImage` / `.deb` | Experimental beta build (CI only, not verified on a real desktop). See docs/TESTERS.md |
| Linux (any distro) | `.tar.gz`, web mode | Experimental static x86_64 server + browser UI, no .deb/AppImage needed. See docs/TESTERS.md |

Each release lists a SHA-256 checksum for the files so you can verify your download. Beta testers: see the [tester guide](docs/TESTERS.md).

### 3. Windows: install and open

1. Run the installer. It is **not signed**, so SmartScreen shows "Windows protected your PC". Choose
   **More info › Run anyway**, only if you downloaded it from this repository's Releases page.
2. Windows needs the **WebView2 Runtime** (included in Windows 11).
3. Open **Sheansuke Agents** and follow [First steps](#first-steps).

**macOS:** the app is **not signed or notarized**, so Gatekeeper may say it cannot be verified. Open the `.dmg`, drag the app to
Applications, then right-click it and choose **Open** (or allow it under System Settings › Privacy & Security), only if you downloaded it
from this repository's Releases page.


## First steps

1. Open **Settings › Providers** and switch on the providers you use. Check that their session is detected.
2. Create a **department** and add agents: pick a provider, a name and, optionally, a model and instructions.
3. Say hello: write `@name hello` in the general chat, or open a private chat with an agent. Start in **simulated** mode to
   try things without using your quota, then switch to **live**.
4. Try `#` to reference a file, or attach one with **+**.
5. Add a **coordinator**, describe a task, review the plan it proposes and approve it to start a flow. Approve or reject the
   cards that appear when agents want to leave the department's folders.

## How it works

```mermaid
flowchart LR
  UI["React interface<br/>(desktop window or browser)"] -- "IPC or local HTTP" --> Engine["Rust engine<br/>runs, approvals, files, flows"]
  Engine -- "stdin/stdout" --> Claude["claude"]
  Engine -- "app-server / exec" --> Codex["codex"]
  Engine -- "agy acp" --> Agy["agy"]
  Claude & Codex & Agy -- "MCP (local, per-turn token)" --> Gate["File and flow tools<br/>+ approvals + activity log"]
  Gate --> Folders[("Department folders")]
```

The Rust engine is the single source of truth for runs, approvals and files; the desktop app and the local web mode use
the same engine. Agents reach files only through the engine's tools, which enforce the department's folders, ask for
approval when needed, keep a trash and log every change. Your data lives in `%USERPROFILE%\.sheansukeagents` (see the
[FAQ](docs/FAQ.md)).

### A live agent turn

```mermaid
sequenceDiagram
  autonumber
  actor User
  participant UI as React UI
  participant Engine as Local Rust engine
  participant Store as SQLite and agent folders
  participant Client as Provider client/runtime
  participant Model as Provider service or local Ollama
  participant Gate as Per-turn local MCP tools
  participant Approval as Approval UI

  User->>UI: Send a message or approve a plan
  UI->>Engine: Submit the turn (IPC or local HTTP)
  Engine->>Store: Read the agent profile and saved context
  Store-->>Engine: Instructions, Skills, guardrails and settings
  Engine->>Client: Start the configured provider client with the turn context
  Client->>Model: Send the request using the user's provider session
  opt The agent requests an app tool
    Model-->>Client: Tool request
    Client->>Gate: Call a local MCP tool for this turn
    Gate->>Engine: Validate the token and requested operation
    Engine->>Approval: Ask the user if the operation needs approval
    Approval-->>Engine: User decision (when needed)
    Engine-->>Gate: Tool result or refusal
    Gate-->>Client: Return the tool result
    Client->>Model: Continue the provider conversation
  end
  Model-->>Client: Response data
  Client-->>Engine: Stream available output/events and report completion
  Engine->>Store: Save chat/run details and applicable flow state
  Engine-->>UI: Return the reply through the local app API
  opt The turn belongs to an active flow
    loop While the flow is active
      UI->>Engine: Refresh flow status periodically
      Engine-->>UI: Current steps, approvals and results
    end
  end
  UI-->>User: Show the reply and progress
```

The Rust engine coordinates execution; the installed provider client communicates with the model. The coordinator is
an agent role run through a provider client, while the engine owns flow state and starts the planned steps. For cloud
providers, the client uses the user's provider session. Ollama runs locally. When an agent calls app tools, the provider
client uses a separate per-turn MCP endpoint and the engine applies its file and approval rules. This is distinct from
the inbound MCP server (other tools submitting work to Sheansuke) and the relay for MCP servers configured by the user.
Flow status is refreshed periodically by the UI; it is not a persistent push connection to the provider. See the
[module map](modules/README.md) for the engine modules and their responsibilities.

## Supported providers

| Provider | Status |
| --- | --- |
| Claude Code | Working; chat, flows and coordinator tested by the author. Image and document attachments have also been tested in the app |
| Codex | Working; chat, flows and coordinator tested by the author. Image and document attachments have also been tested in the app |
| Antigravity (`agy`) | Working through the Agent Client Protocol; chat, flows, images, coordinator, permission cards, Stop and in-app login tested by the author |
| Cursor, Grok, OpenCode | Not available yet |

## Report a bug

Use the round bug button in the app, or **Settings › General › Help**. It prepares a diagnostics block (version, system,
program versions, latest errors) and shows you all of it. We try to remove keys, tokens, e-mail addresses, your name and
folder paths, but that is a best effort: read it before sending. Nothing is sent automatically: you press **Copy report**,
then **Open form** to reach the [public form](https://sheansuke.notion.site/430c8c6daf9d81929ca5dc577c75a1d6), and paste the
block into the Description. Only what you submit reaches the project.

To report a **vulnerability**, do not use that form: see [SECURITY.md](SECURITY.md) (private reporting).

## Documentation

- [FAQ](docs/FAQ.md) · [Preguntas frecuentes](docs/FAQ.es.md)
- [Terms of Use](docs/TERMS.md) · [Términos de uso](docs/TERMS.es.md) (drafts pending legal review)
- [NOTICE](NOTICE) · [Third-party notices](THIRD-PARTY-NOTICES.md)

## For developers

Everything below is for people who want to run or build the code. If you only want to use the app, [install it](#install) from Releases.

### Local web mode

Needs Node.js, pnpm or npm, and Rust (stable, edition 2024). From the project root:

```powershell
npm ci --ignore-scripts --no-audit --no-fund
npm run build
cargo run
```

The program opens your browser at `http://127.0.0.1:4380/?token=…`. The code changes on every start: use the link it
opens or prints (set `SHEANSUKE_NO_BROWSER=1` to stop it opening the browser). Only that link works; other programs on
your computer cannot use the API. The server listens on `127.0.0.1` only.

### Build the installer yourself

```powershell
npm ci --ignore-scripts --no-audit --no-fund
pnpm build:windows        # NSIS installer in src-tauri/target/release/bundle/nsis/
pnpm build:web            # server + web files in dist-web/<platform>-<arch>/ (start with iniciar.bat / iniciar.sh)
```

`pnpm build:mac` and `pnpm build:linux` exist but have **not been verified**; each command must run on its own platform.
For desktop development use `npm run desktop:dev`.

## Contributing

Contributions are welcome. Open an issue (or send a bug report) before a big change, and keep pull requests small.
By contributing you agree that your contribution is licensed under the Apache License 2.0 (section 5 of the License).

### Run the Git browser test

Run npm ci, npm run build, cargo build --locked, npx playwright install chromium, then npm run test:e2e.
The test starts the engine with a temporary profile and a temporary Git repository outside the checkout. Provider and chat
requests are stubbed or blocked; it does not use real provider accounts or read project .env files.

## License

Sheansuke Agents is open source under the [Apache License 2.0](LICENSE). Copyright 2026 Jean Suero (Sheansuke).
If you redistribute it or a work based on it, keep the license and the [NOTICE](NOTICE) file with the
author's credit. The name "Sheansuke" and the logo are not licensed for endorsing other versions.
Third-party components and their licenses are listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
See also the [Terms of Use](docs/TERMS.md) and the [FAQ](docs/FAQ.md) (Spanish: [términos](docs/TERMS.es.md),
[preguntas frecuentes](docs/FAQ.es.md)); both are drafts pending legal review.

<p align="right"><a href="#top">Back to top</a></p>
