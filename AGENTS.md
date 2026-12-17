# Sheansuke Agents engineering guidance

These principles adapt relevant ideas from the GPS project's `.agents` guidance to this application. Inspect the existing code and `modules/README.md` before changing a capability; preserve working behavior and user changes.

## Capability ownership

- Keep presentation, interaction logic, capability-specific rules, and relevant tests together in their owning module when practical. Use the existing module entry points for frontend cross-module dependencies.
- Keep app composition and genuinely shared contracts or infrastructure shared. Extract shared code for actual consumers, not speculative reuse. Do not create empty layers, folders, repositories, or abstractions to satisfy a template.
- The modules are an evolving modular monolith, not isolated DDD bounded contexts. Respect current shared Rust dependencies and update Rust and TypeScript contracts together when they change.
- Desktop and local web use the same Rust engine. Keep execution, persisted run state, approvals, and agent integrations authoritative there; do not duplicate orchestration in a UI or add a second desktop engine.

## Visual and interaction principles

Before designing, editing or reviewing app UI, UX, layout, themes, interactions or CSS, read and apply [.agents/skills/ui-design-standards/SKILL.md](.agents/skills/ui-design-standards/SKILL.md), even if your client does not load skills automatically. Use component-local CSS Modules for new feature styles. Verify affected consumers and report any untested visual states. Run `node scripts/check-ui-styles.mjs` for style changes.

- Preserve the app's existing visual identity and playful department scene. Use consistent spacing, typography, surfaces, and existing style values; extract shared tokens when repetition makes that useful. Do not import GPS's palette or framework-specific component stack by default.
- Give each region a clear purpose and primary action. Keep status, controls, agent names, and supporting text readable; use labels or icons in addition to color to communicate meaning.
- Design for the actual task and available window size. Keep the department, monitor, chat, and settings usable at narrower sizes without hiding essential controls or letting panels overlap.
- Use semantic controls, accessible names, visible focus, and keyboard-operable menus and dialogs. Handle loading, empty, success, error, and disabled states when relevant; do not use invented data to make a state look complete.
- Treat animation as optional feedback, never the sole carrier of status. Respect `prefers-reduced-motion` and avoid unnecessary continuous movement.
- Keep English and Spanish copy consistent with the existing localization approach. Account for different text lengths and avoid hard-coded text in new localized UI.

## State, reliability, and security

- For each state value, identify its owner, consumers, lifetime, reset behavior, and synchronization path. Keep local interaction state local; avoid independent authoritative copies of engine-owned execution or approval state.
- Consider stale or out-of-order responses, restart recovery, partial failures, and safe retries for asynchronous workflows. Show useful errors and recovery actions without exposing raw sensitive details.
- Treat UI input, IPC, and local HTTP requests as trust boundaries. Validate operations at the engine boundary and keep desktop permissions narrowly scoped. Do not expose arbitrary terminal or filesystem access through the interface.
- Use the user's existing official client sessions for real agents. Do not copy credentials, introduce API-key alternatives, or run real quota-consuming tests without explicit approval. Avoid logging credentials, message contents, or other sensitive data unless necessary and explicitly justified.

## Validation

- Run the smallest relevant existing checks, then appropriate broader checks for affected contracts or entry points. Prefer tests of observable behavior and important failure paths over tests that mirror implementation details.
- For visual work, check keyboard behavior, focus, contrast, relevant states, and representative window sizes when practical and permitted. Respect the user's request not to use computer-use verification. Clearly report what was and was not verified.
- Preserve the simulated flow and approval boundary: proposals can be recovered after restart, and `plan.md` is created only after approval. Validate these behaviors when a change affects them.
