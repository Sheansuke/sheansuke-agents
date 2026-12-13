---
name: branch-commit-standards
description: Choose clear Git branch names and reviewable commit messages, and prepare scoped commits or pull requests. Follow the target repository's own rules first.
metadata:
  short-description: Branch and commit conventions
---

# Branch and commit standards

Use this skill when naming or creating a work branch, choosing commit messages, staging changes, or preparing a pull request. It does not authorize committing, pushing, merging, rebasing, or force-pushing; do those only when the user asks.

## Start with the repository's rules

Before recommending a branch or commit format, inspect the current repository guidance, recent history, remotes, and existing branch/PR conventions. Repository rules and the user's explicit choices take precedence over this skill. Do not assume another project's release flow applies here. If the base branch or promotion path is unclear and materially affects the change, ask before choosing it.

## Sheansuke Agents conventions

- `main` is the normal integration branch and PR target. Use another base only when the user or the active release workflow calls for it.
- Name branches by purpose with lowercase kebab-case: `feature/<purpose>`, `fix/<purpose>`, `hotfix/<purpose>` for urgent production fixes, or `chore/<purpose>` for maintenance. Add an area segment only when it makes the purpose clearer, such as `feature/mcp/token-scopes`.
- Start new work from the intended base. Before creating or switching branches, inspect `git status` and preserve uncommitted user changes. Do not reset, rebase, or merge an existing branch just to make it match the base without authorization.
- Prefer Conventional Commit messages when a type clearly describes the change: `feat(scope): ...`, `fix(scope): ...`, `docs(scope): ...`, `test(scope): ...`, `ci(scope): ...`, `refactor(scope): ...`, `perf(scope): ...`, or `chore(scope): ...`. Scope is optional. The repository history uses this style often but does not enforce it consistently; do not rewrite existing history solely to conform.
- Choose the type from the actual effect: `feat` adds behavior; `fix` corrects behavior; `docs` changes documentation; `test` changes tests; `ci` changes automation; `refactor` changes structure without intended behavior change; `perf` improves performance; `chore` is routine maintenance. Use `style` only for formatting-only changes. Do not invent a `merge` type or rewrite Git's revert message.
- Keep each commit to one coherent purpose. A pull request may contain several focused commits when they together deliver one reviewable change.
- Follow `.github/PULL_REQUEST_TEMPLATE.md`; summarize the change, update user-facing documentation when applicable, and report checks actually run.

## Stage and review safely

1. Inspect `git status --short` and the full diff; identify unrelated or user-owned changes.
2. Stage only intended paths or hunks. Avoid `git add -A` when the worktree contains unrelated files.
3. Inspect `git diff --cached` and run `git diff --cached --check` before committing. Confirm no secrets, local evidence, or generated artifacts were included unintentionally.
4. After an authorized commit, verify the commit and remaining worktree. After an authorized push, verify the remote branch points to the pushed commit. Report exactly what was staged, committed, pushed, and checked.

## Branch examples

- `feature/coordinator-capabilities`
- `fix/ui-toggle-alignment`
- `hotfix/mcp-token-validation`
- `chore/ci-cache`

These are naming examples, not permission to create or publish a branch. Use the smallest convention that keeps ownership and purpose clear; add issue IDs or team segments only when the repository requires them.

Source reference: [Notion branch-commit-convention](https://app.notion.com/p/3ebc8c6daf9d81a1bd5fcfe4d0feb81d).
