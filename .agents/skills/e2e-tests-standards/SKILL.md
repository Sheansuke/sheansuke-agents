---
name: e2e-tests-standards
description: Validate Sheansuke Agents UI behavior with Playwright end-to-end tests and browser checks.
metadata:
  short-description: Playwright E2E validation
---

# E2E tests

- Use Playwright for UI checks and E2E tests. Run headless by default. Use Playwright's headed mode when visual inspection is useful.
- Run targeted tests with `npm run test:e2e -- tests/e2e/<file>.spec.ts`. Use the repository's isolated test server and simulated providers.
- Prefer accessible roles and labels. Assert visible outcomes, focus, keyboard behavior and relevant error states. Check representative viewport sizes and themes for visual changes.
- Use temporary fixtures and clean them up. Never run real provider calls without explicit approval.
- Do not use Computer Use, desktop automation, mouse control or tools that control the user's computer. Keep interaction within Playwright's isolated browser.
- Save requested screenshots and other test evidence in `evidences/` with descriptive, stable filenames. Capture only after assertions pass, using isolated fixture data. Exclude credentials and personal information.
- Report what was verified and any limitations, including native desktop behavior that browser tests cannot cover.
