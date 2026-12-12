# Changelog

User-facing changes are summarized here from merged pull requests. This file is not a list of every commit. Changes stay under **Unreleased** until they are included in a published release.

## Unreleased

### Added

- Department task history and a board view for following plans and flows ([#3](https://github.com/Sheansuke/sheansuke-agents/pull/3), [#24](https://github.com/Sheansuke/sheansuke-agents/pull/24)).
- Editable plan subtasks assigned to agents ([#6](https://github.com/Sheansuke/sheansuke-agents/pull/6)).
- Local inbound MCP for submitting department work, with optional token-scoped team inspection and configuration proposals ([#8](https://github.com/Sheansuke/sheansuke-agents/pull/8), [#12](https://github.com/Sheansuke/sheansuke-agents/pull/12), [#22](https://github.com/Sheansuke/sheansuke-agents/pull/22)).
- Optional inbound-MCP auto-accept and coordinator auto-start settings, disabled by default ([#29](https://github.com/Sheansuke/sheansuke-agents/pull/29)).
- Department and agent guardrails as model guidance ([#30](https://github.com/Sheansuke/sheansuke-agents/pull/30)).
- Read-only Git status and diffs, plus user-managed worktree contexts ([#19](https://github.com/Sheansuke/sheansuke-agents/pull/19), [#33](https://github.com/Sheansuke/sheansuke-agents/pull/33), [#34](https://github.com/Sheansuke/sheansuke-agents/pull/34)).
- Run details and paginated chat history for long conversations ([#16](https://github.com/Sheansuke/sheansuke-agents/pull/16), [#23](https://github.com/Sheansuke/sheansuke-agents/pull/23)).
- Keeping the app available in the system tray after closing its window ([#37](https://github.com/Sheansuke/sheansuke-agents/pull/37)).

### Improved

- Codex sign-in is managed by the app instead of reusing the terminal's Codex login ([#38](https://github.com/Sheansuke/sheansuke-agents/pull/38)).
- Local web and MCP security boundaries were strengthened and tested ([#40](https://github.com/Sheansuke/sheansuke-agents/pull/40), [#41](https://github.com/Sheansuke/sheansuke-agents/pull/41)).

## Release process

When a release is published, move the relevant Unreleased entries into a version heading with its publication date. Draft releases and uploaded assets are not published releases.
