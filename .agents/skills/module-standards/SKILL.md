---
name: module-standards
description: Place capability-specific behavior in the module that owns it and define safe cross-module dependencies. Use when adding, splitting, or connecting app modules.
metadata:
  short-description: Capability module boundaries
---

# Capability module standards

Use this skill when adding or changing a capability, moving code between modules, or reviewing cross-module dependencies. Start with `AGENTS.md` and `modules/README.md`; they describe this repository's actual boundaries and override generic architecture templates.

## Keep capability ownership clear

- Put capability-specific UI, interaction logic, state, rules, persistence queries and relevant tests in the owning `modules/<capability>/` area when practical.
- A module may expose a capability that another module uses. Frontend consumers should use the module's `index.ts` entry point; do not reach into another module's internal files. Keep any intentional composition-root exceptions explicit.
- Do not place a one-module helper in `lib/` merely because it is useful. Conversely, do not host a domain-neutral utility used across modules inside one feature module; use `lib-standards` to place that in `lib/`.
- Keep each module's tables, queries and domain decisions with that capability even when the modules share one database connection.

## Respect this app's modular monolith

- These modules are pragmatic capability groupings, not isolated DDD bounded contexts. They share Rust types and engine infrastructure; do not impose microservice boundaries, strict Clean Architecture folder trees, or `core/data/repository` layers without a concrete need.
- Desktop and local web use the same Rust engine. Keep execution, persisted run state, approvals and provider integrations authoritative there; do not create a second engine in the UI.
- Rust modules are included through `src/main.rs` and share engine-root dependencies. When moving a Rust file, preserve its `#[path]` wiring and validate both root and Tauri entry points when appropriate.
- Frontend composition lives in `web/main.tsx`; shared frontend types and transport live in `web/`. Update Rust and TypeScript contracts together when a message or API contract changes; they are not generated from one schema.
- Keep module tests near the logic they verify when practical; use integration or E2E tests for behavior spanning multiple modules.

## Before moving code

1. Identify the current owner, consumers, state lifetime and public entry points.
2. Classify the code as module-owned capability or cross-cutting library utility.
3. Choose the smallest boundary change that follows the ownership rule; avoid broad renames or folder templates.
4. Preserve callers and behavior, update imports/contracts, and run the relevant checks for affected entry points.

