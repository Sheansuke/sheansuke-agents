---
name: ui-design-standards
description: Design, implement or review Sheansuke Agents desktop and local web UI, UX, CSS, themes, layout, responsive behavior, forms, dialogs and interactions. Use for visual regressions and features with visible changes. Skip backend-only changes and the separate marketing site.
---

# Sheansuke Agents UI and UX

Use repository-relative paths. Read AGENTS.md and the relevant module entry in modules/README.md. For a review-only request, report findings without editing.

## Before changing a screen

- Identify the user's task, the primary action and the behavior to preserve. Inspect a nearby working screen and trace the component's other render locations, including portals. The coordinator editor appears in Settings and in the office. Check both when changing shared markup.
- Trace the layout from the panel down to the control. Check the imports in web/main.tsx, inherited styles, CSS specificity, saved sizes and real data. Reproduce bugs with the reported window dimensions when possible. Distinguish an empty department from hidden content.
- Keep the change in the owning module. For visual-only requests preserve existing actions, persistence, shortcuts and layout outside the requested area.

## Design the interaction before laying out content

For significant UI work, design the experience around the user's decisions and workflow. Inspect the current screen and its actual constraints first. Identify the primary task, secondary information, and what the user needs to compare or inspect.

- Explore a small number of useful layouts when the current screen is crowded. Consider tabs for distinct work areas, a contextual inspector for selected items, inline disclosure for secondary details, and dialogs for decisions that need focused attention. Choose the simplest pattern that fits the task.
- Avoid growing a single vertical page by default. Group related information, keep the primary action visible, and reveal detail when it becomes useful. Preserve context and selection when switching views.
- Keep dialogs purposeful. Avoid nested dialogs, unnecessary confirmations, and panels that compete for space. On narrow panels, let an inspector become a full-width detail view with a clear Back action.
- For a substantial redesign, show a visual proposal grounded in the app's actual components, colors, typography and available space. Label conceptual elements and explain the key trade-offs. Treat generated images as design references, then check feasibility in the real layout.
- Check realistic states, including empty, loading, error, long labels, selection and keyboard navigation. Review the result at wide and narrow sizes in both themes when practical. Use Playwright screenshots of the actual UI to refine hierarchy, spacing and interactions.
- Keep the effort proportional. Small fixes can follow existing patterns directly. For larger changes, agree on the direction when a material design decision is still open, and reuse the chosen patterns consistently.

## Visual hierarchy for dashboards and dense panels

Use **Recorded activity** in `modules/dashboard/ui/Dashboard.tsx` as the reference for section headings, filters and selectable summaries. See `Outcomes.tsx`, `OutcomeMetrics.tsx` and `Outcomes.module.css` beside it for responsive metrics, provider comparisons and task lists. Follow the reading order and adapt the layout to the content.

- Decide what the user should notice first, what explains it and what they can do next. Make the answer visible before the explanation. For dashboard sections, place a recognizable accent icon and heading above the panel, aligned with neighboring sections.
- Group scope controls together. Give selects a visible boundary, contrasting surface and arrow at rest. Make navigation look selectable and distinguish the active view from hover and keyboard focus.
- Lead with a small set of decision-making metrics. Give each a short label, dominant value and quieter unit, denominator or coverage hint. Use meaningful icons consistently. Preserve the difference between zero, unavailable and partial data.
- Keep labels close to values. If the eye must cross a wide empty row, use compact columns or a grid. Align equivalent metrics across providers. Keep a table when users need to scan many comparable rows.
- Use more space between groups than within them. Separate related sections with surface changes, restrained elevation and padding. Reserve individual cards for meaningful groups or actions. Avoid nesting a card around every field.
- Put secondary definitions and methodology in accessible disclosures. Keep material limitations visible near the affected value. Give empty states a reason and a useful action when one exists.
- Let actionable indicators open the records behind them. Preserve filters and selection, provide a clear return action and restore focus. Keep static metrics visually distinct from buttons.

### Visual acceptance check

Inspect real Playwright captures with representative data, including sparse or incomplete records. At desktop, medium and 420 px widths, check whether the primary result, current scope and next action are easy to locate. Look for stranded tiles, distant values, clipped labels and oversized empty cards. Reflow the grid before shrinking text.

In light and dark themes, inspect resting, selected, hovered, disabled and keyboard-focused controls. Check computed foreground and background colors, including nested labels and hints. The shared `button:not(:disabled):hover` rule can darken a card while its text stays dark. Set both colors in the owning module and verify the rendered state. After corrections, capture and inspect the affected states again.

## Style boundaries

- Put feature styles next to the component in Component.module.css. Import the class map into React. Anchor every selector in a local class. Scope shared component variants to their host. A portal needs a local class on its rendered root.
- Use :global(...) only beneath a local root for an existing shared or third-party hook. Avoid page-wide element rules, broad descendants, overrides by import order and !important. Remove the superseded rule when moving styles. Keep stable hooks used by tests, tours or focus logic.
- Keep shared scales in web/design-tokens.css. Reuse --ui-space-*, --ui-caption, --ui-secondary, --ui-body, --ui-heading, --ui-title, --ui-radius, --ui-card, --ui-elevation and semantic theme colors from web/hybrid.css. Keep pixel art in the office and readable, restrained surfaces in working panels.
- Treat web/style.css, web/hybrid.css and web/panels.css as shared dependencies. Change them only for a shared concern or a scoped migration. Identify affected screens and verify them. The stylesheet check covers new files, not edits inside old files.

## Interaction and sizing

- Group controls by decision. Make the primary action and current scope explicit. Use short option labels, adjacent help and associated descriptions. Keep English and Spanish copy in the existing localization structure.
- Size to the available panel. Prefer container queries for resizable panes. Allow grid and flex children to shrink where appropriate. Choose a scroll owner per region. Preserve access to actions, desk labels, menus and resize handles without obscuring content.
- Treat remembered sizes as preferences. Check default, oversized saved values, resizing down, keyboard resizing and reset. Allow scrolling when content genuinely exceeds the available space. Check split and expanded modes when relevant.
- Use native controls, visible focus, meaningful accessible names, keyboard navigation and focus return. Preserve unsaved-change handling. Check relevant loading, empty, disabled, success and error states. Convey status beyond color, maintain contrast in both themes and respect reduced motion.

## Verify the change

- Run node scripts/check-ui-styles.mjs and the affected tests. Use npm run build for frontend changes. For browser tests follow .agents/skills/playwright-evidence-standards/SKILL.md. Use isolated fixtures and simulated providers only. Respect restrictions on Computer Use.
- For workspace or shared layout changes run npm run test:e2e -- tests/e2e/hybrid-layout.spec.ts. For settings also select the relevant editor tests. Cover the original failure with an observable assertion, such as a visible resize handle, reachable action, or absence of unwanted overflow.
- Check representative wide and narrow panels, both themes and longer translations where relevant. Inspect the affected screen and a neighboring consumer when permitted. Report exactly what was checked and any unverified states. A successful build alone cannot establish visual correctness.
