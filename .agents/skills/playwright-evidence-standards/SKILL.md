---
name: playwright-evidence-standards
description: Build or update Playwright end-to-end tests and screenshots for Sheansuke Agents using isolated fixtures, simulated providers, and evidence that accurately represents the tested UI.
metadata:
  short-description: Reliable E2E evidence
---

# Playwright and evidence standards

Use this skill for browser E2E coverage, screenshot evidence, or a sequence of promotional feature captures. Read `AGENTS.md`, `playwright.config.ts`, and `scripts/e2e/start-server.mjs` before changing the test harness.

## Keep runs isolated and provider-free

- Use the repository's test-mode server. It creates an isolated temporary app profile, strips provider API keys, and is configured to avoid opening a browser. Preserve those protections.
- Use simulated agent replies and fixture data. Block or intercept live provider endpoints so a test cannot consume a real subscription by accident. Never add real credentials to fixtures, logs, screenshots, or test setup.
- Do not run live quota-consuming provider tests without the user's explicit approval.
- Create unique temporary folders, repositories, departments, tokens, and other mutable fixtures as needed. Keep them outside tracked source data when possible; clean them in `afterEach`/`finally`, including active state, tokens, enabled servers, and temporary files.
- Prefer a bounded scenario that exercises related states in one browser/server session when that improves the user journey. Reuse the configured Playwright server for the suite; do not add repeated app launches without a concrete isolation need. Keep each test independently recoverable and clean.

## Assert behavior before capturing

- Drive the real UI and assert the user-visible result and relevant state transition before taking a screenshot. Do not treat a screenshot, mocked API response, or successful test setup as proof that the interaction worked.
- Use accessible roles, labels, and scoped locators. Avoid brittle selectors when a user-facing locator is available.
- Keep setup fixtures separate from evidence: seed through test APIs or temporary resources, then verify the same result in the UI.
- Capture the actual rendered state. Do not inject or overlay copy, fabricate statuses, or otherwise make a screenshot imply behavior the test did not demonstrate. Crop or redact only irrelevant machine-specific paths and sensitive data, without obscuring the behavior under test.
- Store requested project screenshots in `evidencias/` (or honor `SHEANSUKE_EVIDENCE_DIR` when the test supports it). Use stable, ordered filenames for multi-step journeys and avoid including secrets, personal paths, or real project content.
- If the run is simulated, label the evidence and report as simulated. It proves the app's flow and UI with fixtures; it does not prove a real provider's response, account login, or live integration.

## Keep the suite useful

- Follow the configured single-worker test setup unless parallel execution is proven safe for the shared isolated server and mutable app state.
- Test important user-visible outcomes and failure boundaries, not implementation details that make the suite fragile.
- Keep evidence capture secondary to assertions: a failed assertion must fail the test even if a screenshot was written.
- In the result, distinguish E2E behavior verified, screenshots generated, simulated versus live paths, and any platform or provider behavior not covered. Do not call mock evidence a live verification.
