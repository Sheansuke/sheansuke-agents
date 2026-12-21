# Security

Sheansuke Agents is an early project (version 0.1.0, "MVP in active development"). It has **not** been audited and holds no
security certification. This page says how to report a problem, what the app does and does not protect, and where the known
gaps are. Spanish: [SECURITY.es.md](SECURITY.es.md).

## Reporting a vulnerability

Please report it **privately**, not in a public issue and not in the in-app bug form (that form is public).

1. **Preferred:** GitHub private vulnerability reporting, from the repository's **Security** tab › **Report a vulnerability**
   (<https://github.com/Sheansuke/sheansuke-agents/security/advisories/new>).
2. **Otherwise:** email <sheansuke@gmail.com> (the contact published in [docs/TERMS.md](docs/TERMS.md)) with the subject
   "Security: Sheansuke Agents".

Include the version (Settings › About), your system, what you did and what happened. Do not attach other people's data or real
keys. This is a one-person project: I will try to answer within a few days, but I cannot promise a deadline or a bounty.

## Supported versions

Only the latest release and the `main` branch get fixes. There are no long-term support branches.

## What runs where

- **Everything runs on your computer.** The desktop app (Tauri) and the local web mode use the same Rust engine. There is no
  project server and no account.
- **Local servers listen on loopback only.** The web mode binds `127.0.0.1:4380`; its API needs a secret that is random at every
  start (it travels in the link the program opens), and requests with a foreign `Origin` are refused. The file tools the agents
  use run through a second server on `127.0.0.1` and a random port, with a token that is specific to each turn.
- **No telemetry (checked).** On version 0.1.0 I looked for it in the code: the Rust dependencies (`Cargo.toml`,
  `src-tauri/Cargo.toml`) have no analytics, crash-reporting or updater crate, the Tauri configuration has no updater and its
  content policy only allows local connections, the page code only calls the local API, and the only HTTP client in the engine
  (`reqwest`, in `modules/app-mcps/proxy.rs`) is used to talk to the HTTP MCP servers **you** add. This is a code scan, not a
  network capture, and it describes the app itself. The provider programs it starts have their own policies.

## Permission model

- **File gate.** Agents reach files only through the app's file tools. Inside a department's own folder and the folders you
  assigned they can read and write. Anything outside those, sensitive files (keys, `.env`) and links to other places wait for
  your approval on a card. Antigravity's provider-native shell execution is blocked; to propose a command, it must use the app's
  `run_command` tool, which follows the approval rules below.
- **Agent shell commands (development build).** A command runs only after approval of its complete text and working folder;
  a remembered approval is scoped to that exact command, folder, shell, OS, agent, department, and task. It runs as your user,
  without an operating-system sandbox, so it can read or modify other files available to that user and use the network. Project
  scripts (for example `npm run test`) can execute arbitrary code. The child process receives a reduced environment containing
  runtime and temporary-folder variables, not the engine's provider credentials, app tokens, or arbitrary process overrides.
  Commands and their bounded output are stored in the local database. Their changes bypass the app's file gate, activity log,
  trash, and Undo. Cancellation is best effort; a process may escape descendant cleanup. Live provider integration and macOS
  execution have not been verified for this feature.
- **Trash.** Deleted files go to a trash you can restore from, and the previous version of a replaced file is kept (the
  activity log keeps up to 50 MB of them).
- **Undo.** You can preview and undo what an agent did through the app's file tools: one reply, a whole flow, or some steps.
  Nothing is changed without a preview, and what Undo replaces goes to the trash first. **Undo does not cover:** calls to MCP
  servers, shell commands, and the file tools that an agent has of its own (Antigravity inside its workspace), because those do
  not pass through the log. Files you changed after the agent are only touched if you tick them. Keep backups.
- **MCP servers you add** run with your user's permissions (a stdio server is a program on your computer; an HTTP server
  receives what the agent sends it). By default a tool that the server does not mark as read-only asks for approval; you can set
  a server to "allow", which skips that. Add only servers you trust.

## Data that can leave your computer

- **Provider requests.** Claude Code, Codex and Antigravity are started with **your own** logins. What you write, files you
  attach, text extracted from documents and file paths go to those providers' services, under their terms. The app never asks
  for API keys and removes API-key variables from the programs it starts. For Codex, the app keeps its own login in its own
  Codex folder (Settings › Providers › Codex › Sign in); it never reads, copies or changes your `~/.codex/auth.json`.
- **HTTP MCP servers** you configure receive the requests the agents make to them, with the headers you set. Remote endpoints require HTTPS; unencrypted HTTP is accepted only for localhost or a loopback IP so configured headers are not sent in cleartext over the network.
- **The bug report is never sent by the app.** The button prepares a text (version, system, agent program versions, latest
  errors), shows **all** of it, and only copies it or opens the public form when you press the buttons. The app tries to remove
  keys, tokens, e-mail addresses, your name and folder paths, but that is a best effort: read it before you paste it, and never
  put a vulnerability in that form.

## The installers are not signed

The Windows installer is not code-signed (SmartScreen will warn) and the macOS app is not signed or notarized (Gatekeeper may
say it cannot be verified). Download only from this repository's releases, and compare the file with what the release page
shows. Windows is the most tested platform; macOS and Linux have had less testing.

## Known limits

### MCP process and approval boundaries

Stdio MCP servers receive a small runtime environment and the variables explicitly configured for that server. This is environment filtering, not an OS sandbox. A server can still access resources available to the current user.

Provider clients also inherit only runtime paths and selected provider configuration directories. Explicit client options are added afterward. This filtering does not restrict access to files in the user's home directory.

New MCP servers default to asking for every tool call. In Automatic mode, a tool marked read-only asks for consent on its first call. Consent is reused only for the same running server, tool description and arguments; restarting the server or changing its configuration requires consent again. The read-only annotation is supplied by the server and is not proof of safety. Always allow explicitly trusts the entire server.

MCP HTTP URLs must not contain credentials, query parameters or fragments. Put tokens in protected headers. Existing URLs that violate this rule must be reconfigured before use. Remove any old secrets from the configuration file and rotate them if they may have been exposed.

Dependency checks run in the `Dependency security audit` workflow for the engine, desktop and JavaScript lockfiles. A clean audit does not establish that dependencies are free of vulnerabilities.

- **MCP secrets on macOS and Linux.** Environment values and header values of MCP servers are sealed with the Windows DPAPI on
  Windows. On macOS and Linux they are stored as text in `~/.sheansukeagents/mcp-servers.json`, protected only by file
  permissions (mode 0600, set when the file is created and tightened at startup if an older version left it wider). Anything
  that can read your user's files (a backup, another program you run, an administrator) can read them. Using the system keychain
  is being considered.
  The recommended next step is a platform credential-store adapter (macOS Keychain and Linux Secret Service), with
  verified migration of existing values before removing plaintext copies. Linux may lack an unlocked Secret Service
  in headless sessions. In that case, keep existing data intact and report the unavailable store; do not silently
  downgrade new secrets to plaintext. This platform migration requires testing on both operating systems.
- **Codex and Antigravity are not sandboxed by the app.** The app asks Codex for a read-only sandbox, no approvals and no
  built-in tools, and gives it its file tools through the app; Claude Code is started with a restricted tool list. Those
  restrictions are flags that the provider programs are expected to honor. The app does not add an operating-system sandbox, so
  a bug or change in a provider program could bypass them. Antigravity has its own file tools inside its workspace that skip the
  app's trash and activity log.
- **Prompt injection.** A file or web page an agent reads can contain instructions. The approval cards and the file gate limit
  what an agent can do, but they cannot decide for you what is safe.
- **No certification.** Automated checks do not certify the app. Keep backups of the folders you give to agents.
