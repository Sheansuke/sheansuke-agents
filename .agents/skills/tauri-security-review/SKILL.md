---
name: tauri-security-review
description: Review and harden security boundaries in Tauri 2 applications. Use for a requested security assessment or when a change materially affects Tauri permissions, capabilities, IPC, scopes, asset protocol, CSP, headers, plugins, or runtime authority.
---

# Tauri security review

Review how untrusted input reaches authority, then validate the real enforcement point. Treat the webview, IPC arguments, local HTTP requests, plugin responses, imported files, MCP results, and provider output as untrusted. Report evidence and limits; a configuration review is not proof of runtime behavior.

## Review approach

1. Identify the exact Tauri version, enabled plugins/features, windows, webview origins, protocols, commands, and build modes from the current repository. Do not assume old findings or remembered configuration still apply.
2. Trace each important path from actor and input to the operation it can cause: filesystem, process execution, network, credentials, application state, or user approval. Check callers and the Rust-side enforcement, not just the UI or capability declaration.
3. Review each window's capabilities and plugin permissions for least privilege. Check scopes on filesystem, shell, dialog, asset, and other plugin APIs. Avoid broad permissions unless a concrete feature requires them. Verify behavior when a window is added, renamed, navigates, or loads remote content.
4. Review custom IPC commands separately from plugin permissions. In this project, desktop and local web share the Rust engine; trace both entry points and keep authorization and validation at the engine boundary. Do not infer that a plugin capability or a frontend control restricts a custom Rust command.
5. Review the asset protocol only when enabled or proposed. Check which paths and protocols can be exposed, whether scopes are narrow, and whether symlinks, traversal, or user-controlled paths can cross the intended boundary. Prefer leaving it disabled when the application does not need it.
6. Review production and development CSP separately. Keep production sources narrow; account for scripts, styles, images, fonts, connections, workers, frames, objects, and base URLs according to actual app needs. Treat `unsafe-inline`, `unsafe-eval`, wildcard sources, and remote origins as exceptions requiring a concrete explanation. A CSP reduces exploit impact; it does not replace input validation or authorization.
7. Review HTTP response headers on every HTTP surface independently of Tauri's webview CSP. For local servers, verify actual responses and Host/Origin/token behavior; do not assume desktop configuration headers are applied by an Axum or other server.
8. Review lifecycle and runtime authority: window creation and navigation, startup/shutdown, deep links, single-instance handoff, updater/signature configuration, child processes, plugin initialization, and cleanup. Confirm which process owns each credential and what authority survives restart or cancellation.
9. Check dependency and plugin provenance, lockfiles, enabled features, release/debug differences, signing and update configuration. Use the repository's package manager for any authorized checks; this repository uses pnpm. Do not run live provider or quota-consuming operations without explicit authorization.
10. Validate a suspected issue with the smallest isolated test that demonstrates the boundary. Review the production build or runtime when claims depend on generated Tauri configuration, platform webviews, headers, signing, or packaged assets. Separate static evidence from runtime verification.

## Project-specific context

- This application is a modular monolith. Tauri desktop and local web use the same Rust engine; do not introduce a second authority or orchestration path in the frontend.
- Provider isolation flags are not an operating-system sandbox. Approved shell commands run with the user's permissions and can access files/network available to that user; describe this as a product boundary and inspect approval, environment, cancellation, and output handling.
- MCP servers may receive configured headers/environment values and return untrusted data. Check redaction on every result shape, including nested structured values, before data reaches an agent, activity summary, or log.
- Re-check current Tauri configuration and registered commands on every review. Prior observations such as a single window, a restrictive CSP, or a disabled asset protocol are not permanent guarantees.
- If an automated scanner fails to start, continue a bounded manual review where possible and record the failure. Never describe a failed or partial scan as a clean security result.

## Findings and reporting

For each finding, state the affected path, attacker prerequisites, concrete impact, source evidence, and the control that failed. Give a severity grounded in exploitability and impact; distinguish a vulnerability from a documented product limitation or a hardening suggestion. Recommend the smallest effective fix and a regression check. Summarize reviewed surfaces, tests, unverified platforms/runtime behavior, and remaining coverage. Do not claim a complete audit from a focused review.

## References

Use the Tauri v2 documentation as the primary source, and check the page relevant to the surface under review:

- [Security overview](https://v2.tauri.app/es/security/)
- [Permissions](https://v2.tauri.app/es/security/permissions/)
- [Scopes](https://v2.tauri.app/es/security/scope/)
- [Capabilities](https://v2.tauri.app/es/security/capabilities/)
- [Asset protocol](https://v2.tauri.app/es/security/asset-protocol/)
- [Content Security Policy](https://v2.tauri.app/es/security/csp/)
- [HTTP headers](https://v2.tauri.app/es/security/http-headers/)
- [Ecosystem](https://v2.tauri.app/es/security/ecosystem/)
- [Lifecycle](https://v2.tauri.app/es/security/lifecycle/)
- [Future security work](https://v2.tauri.app/es/security/future/)
- [Runtime authority](https://v2.tauri.app/es/security/runtime-authority/)

[SkillDB's Tauri security skill](https://skilldb.dev/skills/tauri-skills/tauri-security) is a third-party checklist, not the authority for Tauri behavior. Verify its suggestions against the current Tauri documentation and this repository's actual version and code.
