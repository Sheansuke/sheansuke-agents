---
name: lib-standards
description: Decide whether shared infrastructure or a reusable utility belongs in the app library, and define a small public API for it. Use when code is used across capability modules.
metadata:
  short-description: Shared library boundaries
---

# Shared library standards

Use this skill when adding, moving, or reviewing code that multiple capability modules use. Read the repository's `AGENTS.md` and architecture/module guide first; those rules take precedence.

## Ownership rule

- Put domain-neutral utilities and cross-cutting infrastructure used by multiple modules in the shared `lib/` area. Examples include a common SQLite connection factory/configuration and shared application-data path helpers.
- Do not leave a generic shared utility owned by an unrelated feature module just because that module was the first caller. If several modules depend on it, give it a neutral library owner and make its API available there.
- Keep a reusable domain capability in the module that owns it. Other modules may call that capability through its public API; reuse alone does not turn domain behavior into a library utility.
- Keep module-specific tables, queries, migrations, policies, and data transformations beside the capability that owns them. A shared database connection does not make every store a `lib` concern.

## Keep the library small and intentional

- Move code only when real cross-module use exists or the task clearly establishes shared infrastructure. Do not create a generic `utils` or `common` dumping ground for hypothetical reuse.
- Give each library area one clear responsibility and a small API. Avoid wrappers or Clean Architecture layers that only forward calls.
- Keep application entry-point composition and genuinely shared contracts at their existing composition boundary unless a concrete ownership problem calls for moving them.
- Preserve existing behavior while extracting shared code. Keep one source of truth for configuration, errors and resource ownership.

## Sheansuke Agents example

The app uses one SQLite database. The connection setup is shared infrastructure and belongs in `lib/database`; feature-owned SQL and schema responsibilities stay in their modules. `modules/agents-chat/storage.rs` currently also exposes `app_root()` and `open_db()` to other modules. Treat those as shared-library candidates when changing this area; do not assume that moving only the low-level `open_at()` function completes the ownership separation.

## Review questions

1. Which modules call this code today? Confirm from imports and call sites.
2. Is it generic infrastructure or an API for one module's capability?
3. Does `lib/` own the shared mechanism while feature modules retain their own data rules?
4. Can the extraction preserve current consumers and avoid a second implementation?

