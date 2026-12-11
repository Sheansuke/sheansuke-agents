# FAQ

[Español](FAQ.es.md)

> Short answers for testers. Statements about legal terms are marked *Review* until a lawyer has looked at them.

## What is Sheansuke Agents?

A desktop app (and a local web mode) where you run a small team of AI coding agents as a "department": private chats, group chats, flows where agents work in order, a coordinator that proposes plans, file approvals and a pixel-art office scene. It drives the official Claude Code, Codex and Antigravity programs you already have; it does not include a model.

## Can I use my own Claude, Codex or Antigravity subscription?

**Yes: that is the point.** The app has no models of its own and sells no AI access. It drives the official Claude Code, Codex and Antigravity programs on your computer, signed in with **your own accounts**, so your agents use the plans you already pay for. Every user is responsible for their own accounts, plan limits and for following each provider's terms and policies. Providers may limit, change or forbid automated or third-party use of their products, and the project cannot promise they will not. See [TERMS.md](TERMS.md).

## Where is my data?

On your computer, in your user folder:

- `%USERPROFILE%\.sheansukeagents\` on Windows (`~/.sheansukeagents/` on macOS and Linux): the database with chats, settings and approvals; one folder per department (`resources/`, `outputs/`, skills); agent folders; the trash for deleted agents and files; file-activity logs; the cache of shrunk images; and the app's own Codex folder.
- Your department's **assigned folders** stay where they are; the app only gets access to them.
- In the web mode, a `.sheansuke` folder next to where you start it holds run files and temporary chat folders.
- Preferences such as language, theme and notifications live in the browser or app storage.

MCP server secrets are sealed with Windows' DPAPI for your Windows user. On macOS and Linux they are **not encrypted**: they are kept as text in `~/.sheansukeagents/mcp-servers.json`, readable only by your user (file mode 0600) but not protected from anything that runs as you or reads your backups (a known gap). See [SECURITY.md](../SECURITY.md).

## Does it send data anywhere?

The project collects nothing: no account, analytics or telemetry. What leaves your computer is what the provider programs send to their own services (your messages, attached files and the text extracted from documents, plus file paths) and what any HTTP MCP server you add receives. The local web mode listens only on `127.0.0.1` and needs a secret link that changes at every start. See [TERMS.md](TERMS.md).

## How do provider logins work?

The app never asks for API keys and removes API-key variables from the programs it starts. You sign in with the official programs (or use **Sign in** under Settings › Providers for Antigravity); the app does not store provider passwords. Two details to know:

- **Codex:** in the default mode the app copies your Codex `auth.json` into its own Codex folder, and writes the renewed login back to yours. A "own login" mode keeps a separate login instead.
- **Antigravity:** the code you paste in the in-app login goes straight to `agy` and is not saved or logged by the app.

## What can agents do to my files?

Inside a department's own folder and the folders you assigned they can read and write; anything outside those, sensitive files (keys, `.env`) and links to other places ask for your approval on a card. Antigravity's provider-native shell execution is blocked; to propose a non-interactive command, it must use the app's `run_command` tool, which asks for approval on a card. Deleted files go to a trash you can restore from. Antigravity's own file tools inside its workspace do not go through the app's trash or activity log. Keep backups.

## How do I undo what an agent did?

A one-click undo for a whole turn or flow is **planned but not built yet**. Today: restore deleted files from the trash, and use the file-activity log (it keeps the previous version of files it replaces, up to 50 MB). Please back up your folders.

## How do I report a bug?

Click the round bug button, or **Report a bug** in Settings. It prepares a diagnostics block and shows you all of it; press **Copy report**, then **Open form**, and paste the block into the Description. Nothing is sent automatically. The block never includes chat content, and we try to remove keys, user name and folder paths, but that is a best effort: review it before sending. For a security vulnerability, do not use the form: see [SECURITY.md](../SECURITY.md).

## Can I donate?

Donations are voluntary. They give no support, priority, rights or warranty, and they do not change the license. *Review.*

## What license is it under?

Apache License 2.0: you can use, copy, modify and distribute it, also commercially, as long as you keep the license and the [NOTICE](../NOTICE) (with the author's credit). The software comes without warranty. The name and logo are not licensed for endorsing other versions. Third-party components are listed in [THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md). *Review.*

## How can I contact the author?

Jean Suero (Sheansuke): Discord `sheansuke`, GitHub <https://github.com/sheansuke>, X <https://x.com/Sheansuke>, email <sheansuke@gmail.com>. For bugs, please use **Report a bug** so the report arrives with diagnostics.
