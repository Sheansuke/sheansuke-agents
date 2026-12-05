# Application modules

The folders group the UI and engine code for related capabilities. The app is one modular monolith: the Windows and local-web entry points use the same Rust engine and the same persisted run format.

- `agents-chat`: chat UI, command parsing, and the Rust direct-chat use case.
- `monitor`: run and approval UI, Rust run operations, and snapshot loading.
- `orchestration`: the execution pipeline and the official-client adapters used by both the pipeline and direct chat.
- `virtual-department`: department presentation and interaction menu; it reads shared state and does not own agent execution.
- `settings`: language settings UI and preference handling.
- `agent-skills`: per-agent skills (standard `SKILL.md` folders under `%USERPROFILE%\.sheansukeagents\agents\<id>\skills`), the catalog resolution by origin priority, the per-turn delivery budget, and the skills UI used by the scene and Settings > Agents.
- `agent-files`: the agents' file tools (phase C.1): path rules and approvals (`access.rs`: department roots, sensitive and protected paths, trash, activity log), the local MCP endpoint the CLIs call during a live chat turn (`gate.rs`), and the approval bubble, chat notice and activity log UI.
- `app-mcps`: the app's own MCP servers (phase C.3): their settings file with DPAPI-sealed secrets and the JSON import (`store.rs`), the relay the CLIs reach through the `agent-files` gate (`/mcp/<turn>/s/<name>`) that starts or calls the real servers, applies the approval policy, limits and logging, and summarises the calls under the reply (`proxy.rs`), and Settings > MCPs (`ui/`). `testdata/fake-mcp.mjs` is a dependency-free stdio server for tests.
- `terminal`: the user's own shells in the bottom panel: shell detection and pseudo consoles (ConPTY on Windows) with a screen mirror for redraws (`backend.rs`), the local-web routes and the per-start WebSocket token (`web.rs`), and the bottom panel with its Terminal/Output tabs and the renameable terminal list (`ui/`). Terminals live in the engine until closed or the app ends.
- `agent-output`: the in-memory activity log (last 2000 entries) fed by chat, flows, file tools, MCP calls and approvals (`log.rs`), and the Output tab that localizes and filters it (`ui/`).

Frontend imports should use a module's `index.ts` entry point. `web/main.tsx` composes the modules and holds agent configuration used by several capabilities. The current shared frontend types and transport remain in `web/`; shared Rust state, domain types, filesystem helpers, and HTTP entry-point glue remain in `src/main.rs`. Rust backend modules currently share those items through the engine root; these folders are not yet strictly isolated DDD bounded contexts. Avoid adding another orchestration engine or duplicating run state across views.

The Rust modules are compiled from `src/main.rs`; the desktop crate includes that same engine. Do not move a backend file without updating its `#[path]` declaration and checking both entry points. There is no generated shared contract between Rust and TypeScript yet; changes to messages must keep both sides compatible.
