import {test, expect} from "@playwright/test";
import {mkdir} from "node:fs/promises";
import {join} from "node:path";

test("review a pending MCP migration from the workspace and reopen it after Escape", async ({page, baseURL}) => {
  const plan = {
    source: {label: "Newsletter workflow"}, departmentName: "Editorial", willCreateDepartment: true,
    items: [], gaps: [], assumptions: [], manual: [], warnings: []
  };
  await page.route("**/*", route => {
    const url = new URL(route.request().url());
    if (url.origin !== new URL(baseURL!).origin) return route.abort();
    if (url.pathname === "/api/inbound/migrationPreviews") return route.fulfill({
      json: {previews: [{id: "review-fixture", tokenName: "Integration test", plan}]}
    });
    if (/^\/api\/(providers|usage|models)(\/|$)/.test(url.pathname)) return route.fulfill({json: []});
    if (url.pathname.startsWith("/api/chat")) return route.abort();
    return route.continue();
  });
  await page.setViewportSize({width: 800, height: 700});
  await page.addInitScript(() => localStorage.setItem("department-theme", "dark"));
  await page.goto("/?token=playwright-fixture-token-not-a-secret");
  const review = page.getByRole("button", {name: "Review migration (1)"});
  await expect(review).toBeVisible();
  const dialog = page.getByRole("dialog", {name: "Migrations"});
  await expect(dialog).toBeHidden();
  await review.click();
  await expect(dialog.getByRole("heading", {name: "Newsletter workflow"})).toBeVisible();
  await expect(dialog.getByRole("button", {name: "Apply 0 changes"})).toBeDisabled();
  expect(await dialog.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true);
  if (process.env.SHEANSUKE_EVIDENCE_DIR) {
    await mkdir(process.env.SHEANSUKE_EVIDENCE_DIR, {recursive: true});
    await page.screenshot({path: join(process.env.SHEANSUKE_EVIDENCE_DIR, "migration-review-dialog.png")});
  }
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(review).toBeFocused();
  await review.click();
  await expect(dialog).toBeVisible();
});
