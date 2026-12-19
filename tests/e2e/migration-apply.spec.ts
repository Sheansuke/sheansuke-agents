import {test, expect} from "@playwright/test";
import {mkdir} from "node:fs/promises";
import {join} from "node:path";

const row = (id: string, section: string, over: Record<string, unknown> = {}) => ({
  id, section, kind: "x", action: "create", title: id, evidence: [], inferred: false, selectable: true, defaultSelected: true,
  dependsOn: [], problems: [], flags: [], meta: null, ...over
});
const plan = {
  planHash: "sha256:a", source: {tool: "claude-code", label: "Newsletter workflow"}, objective: "Weekly newsletter", departmentId: null,
  departmentName: "Editorial", willCreateDepartment: true,
  items: [
    row("department", "department", {selectable: false, defaultSelected: false}),
    row("coordinator", "coordinator", {title: "Lead", provides: "coordinator", text: "You plan the newsletter."}),
    row("agent:writer", "agents", {title: "Writer", provides: "agent", text: "Writes sections."}),
    row("instructions:writer", "instructions", {title: "Writer", kind: "agent.create", dependsOn: ["agent:writer"], text: "Visit https://example.com for the style.", flags: ["link"]}),
    row("flow", "flow", {title: "flow", provides: "flow", dependsOn: ["agent:writer"], text: "1. Writer"})
  ],
  gaps: [], assumptions: [], manual: [{agentRef: "writer", kind: "folders", blocking: false, note: "Assign the project folder."}], warnings: [],
  limits: {changes: 4, maxChanges: 40, textChars: 100, maxTextChars: 120000}, readiness: {verdict: "operational", missing: []}, wouldBeNoop: false
};

test("one Apply sends the ticked rows, asks for the flagged row's confirmation and shows saved, not working", async ({page, baseURL}) => {
  let applied: Record<string, unknown> | null = null;
  const fixture = (status: "pending" | "applied") => ({id: "p1", tokenName: "Integration test", departmentId: null, departmentName: "Editorial", planHash: "sha256:a", createdAt: 1,
    status, interrupted: false, createdDepartment: status === "applied", plan,
    result: status === "applied" ? {batchId: "b", departmentId: "d", applied: 4, readiness: {verdict: "operational_with_manual_items", missing: []}, savedNotVerified: true, gaps: [], assumptions: [], manual: plan.manual} : null});
  await page.route("**/*", async route => {
    const url = new URL(route.request().url());
    if (url.origin !== new URL(baseURL!).origin) return route.abort();
    if (url.pathname === "/api/inbound/migrationPreviews") return route.fulfill({json: {previews: [fixture(applied ? "applied" : "pending")]}});
    if (url.pathname === "/api/inbound/migrationApply") { applied = route.request().postDataJSON(); return route.fulfill({json: {ok: true}}); }
    if (/^\/api\/(providers|usage|models)(\/|$)/.test(url.pathname)) return route.fulfill({json: []});
    if (url.pathname.startsWith("/api/chat")) return route.abort();
    return route.continue();
  });
  await page.setViewportSize({width: 420, height: 800});
  await page.addInitScript(() => localStorage.setItem("department-theme", "dark"));
  await page.goto("/?token=playwright-fixture-token-not-a-secret");
  await page.getByRole("button", {name: "Review migration (1)"}).click();
  const dialog = page.getByRole("dialog", {name: "Migrations"});
  const apply = dialog.getByRole("button", {name: /^Apply \d+ change/});
  await expect(apply).toBeDisabled();
  await expect(dialog.getByText("Confirm the warning of the ticked rows.").first()).toBeVisible();
  expect(await dialog.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true);
  if (process.env.SHEANSUKE_EVIDENCE_DIR) {
    await mkdir(process.env.SHEANSUKE_EVIDENCE_DIR, {recursive: true});
    await page.screenshot({path: join(process.env.SHEANSUKE_EVIDENCE_DIR, "migration-apply-dark-narrow.png")});
  }
  await dialog.getByLabel("I understand this row's warning and want it applied").check();
  await expect(apply).toBeEnabled();
  await apply.click();
  await expect(dialog.getByText("Configuration saved.")).toBeVisible();
  expect(applied).toMatchObject({previewId: "p1", selected: ["coordinator", "agent:writer", "instructions:writer", "flow"], confirmed: ["instructions:writer"], acceptIncomplete: false});
  await expect(dialog.getByText("Assign the project folder.")).toBeVisible();
  await expect(dialog.getByText(/Nobody has tested yet/)).toBeVisible();
  if (process.env.SHEANSUKE_EVIDENCE_DIR) await page.screenshot({path: join(process.env.SHEANSUKE_EVIDENCE_DIR, "migration-applied-dark-narrow.png")});
});

test("an empty department left by a stopped attempt is shown and can be removed with one explicit click", async ({page, baseURL}) => {
  let discarded: Record<string, unknown> | null = null;
  await page.route("**/*", async route => {
    const url = new URL(route.request().url());
    if (url.origin !== new URL(baseURL!).origin) return route.abort();
    if (url.pathname === "/api/inbound/migrationPreviews") return route.fulfill({json: {previews: discarded ? [] : [{id: "p2", tokenName: "Integration test", departmentId: "d9", departmentName: "Editorial", planHash: "sha256:b", createdAt: 1,
      status: "pending", interrupted: false, createdDepartment: true, result: null, plan}]}});
    if (url.pathname === "/api/inbound/migrationDiscard") { discarded = route.request().postDataJSON(); return route.fulfill({json: {discarded: "d9"}}); }
    if (/^\/api\/(providers|usage|models)(\/|$)/.test(url.pathname)) return route.fulfill({json: []});
    if (url.pathname.startsWith("/api/chat")) return route.abort();
    return route.continue();
  });
  await page.setViewportSize({width: 420, height: 800});
  await page.goto("/?token=playwright-fixture-token-not-a-secret");
  await page.getByRole("button", {name: "Review migration (1)"}).click();
  const dialog = page.getByRole("dialog", {name: "Migrations"});
  await expect(dialog.getByText(/created this migration's department and nothing was applied/)).toBeVisible();
  await dialog.getByRole("button", {name: "Remove the empty department"}).click();
  await expect.poll(() => discarded).toMatchObject({previewId: "p2"});
  expect(await dialog.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true);
});
