---
name: database-migration-standards
description: Design, implement, or review SQLite schema migrations for Sheansuke Agents while preserving existing user data and supporting upgrades from older app databases.
metadata:
  short-description: Safe SQLite migrations
---

# Database migration standards

Use this skill when changing persisted schema or startup migration behavior. Read `AGENTS.md`, `modules/README.md`, and the current database initialization path first; follow the existing migration style instead of introducing a second framework.

## Ownership and versioning

- Keep each feature's tables, queries, and migration logic with its owning module. Shared connection setup belongs in `lib/database`; that does not make feature schemas shared-library concerns.
- `modules/agents-chat/storage.rs::prepare` coordinates the current schema upgrade and invokes module migrations. Check the current `SCHEMA_VERSION` and migration order before editing.
- `PRAGMA user_version` is database-wide. Coordinate version increments through the existing startup path; do not let independent modules claim conflicting versions.
- Some later changes use guarded, idempotent `ensure_*` helpers without a schema-version increment. Inspect the relevant neighboring code and preserve that distinction when appropriate.

## Migration behavior

- Preserve existing rows, identifiers, relationships, defaults, indexes, triggers, and FTS behavior unless the requested change explicitly changes them.
- Make a versioned migration and its version update atomic using the repository's transaction pattern. A failed migration must not leave a partially upgraded schema or data.
- Make repeat startup safe. Guard additive changes using the established existence checks or `IF NOT EXISTS` pattern; do not blindly rerun non-idempotent `ALTER TABLE` statements.
- Consider foreign-key behavior, legacy table/column names, SQLite constraints, and supported SQLite features before choosing a rewrite. For table rebuilds, preserve indexes, triggers, constraints, and dependent data.
- Treat destructive transformations, data loss, or changes to user-visible defaults as explicit product decisions, not migration cleanup.

## Tests and validation

- Build a small in-memory or temporary SQLite fixture representing the schema version(s) actually affected. Run the real migration path against it.
- Assert both the new schema and preservation of representative old data, relationships, and important constraints. Include failure atomicity when a migration can fail partway through.
- Verify fresh database initialization and repeat initialization when the change affects either path.
- Run the narrow Rust test filter first, then the relevant broader Rust checks. Since local web and Tauri share the Rust engine, validate both entry points when wiring or shared contracts are affected.
- Report which starting schema versions and entry points were exercised. A successful compile alone does not prove an upgrade preserves user data.
