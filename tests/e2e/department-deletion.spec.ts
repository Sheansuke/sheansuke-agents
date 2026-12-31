import {expect, request, test} from "@playwright/test";

const origin = "http://127.0.0.1:" + (process.env.SHEANSUKE_TEST_PORT ?? "4380");
const token = "playwright-fixture-token-not-a-secret";

test("department deletion preserves lobby agents or removes department agents", async ({page}, testInfo) => {
  const api = await request.newContext({baseURL: origin, extraHTTPHeaders: {"X-Sheansuke-UI": token}});
  async function json<T>(path: string, options?: Parameters<typeof api.fetch>[1]): Promise<T> {
    const response = await api.fetch(path, options);
    expect(response.ok(), path).toBeTruthy();
    return response.json() as Promise<T>;
  }
  try {
    await page.route("**/*", route => {
      const url = new URL(route.request().url());
      if (url.origin !== origin) return route.abort();
      if (url.pathname === "/api/providers" || url.pathname.startsWith("/api/models/") || url.pathname.startsWith("/api/usage/"))
        return route.fulfill({json: []});
      if (url.pathname === "/api/chat") return route.abort();
      return route.continue();
    });
    for (const mode of ["lobby", "delete"] as const) {
      const name = mode === "lobby" ? "Fixture Lobby" : "Fixture Delete";
      const department = await json<{id: string}>("/api/departments", {method: "POST", data: {name}});
      const agent = await json<{id: string}>("/api/agents", {
        method: "POST", data: {name: mode === "lobby" ? "LobbyTester" : "DeleteTester", provider: "claude", departmentId: department.id}
      });
      await page.goto("/?token=" + token);
      await page.evaluate(theme => localStorage.setItem("department-theme", theme), mode === "lobby" ? "light" : "dark");
      await page.reload();
      await page.getByRole("button", {name: "Settings", exact: true}).click();
      const settings = page.getByRole("dialog", {name: "Settings"});
      await settings.getByRole("navigation", {name: "Settings"}).getByRole("button", {name: "Agents"}).click();
      await settings.getByRole("button", {name: new RegExp(name)}).click();
      const rename = settings.getByRole("button", {name: "Rename", exact: true});
      const remove = settings.getByRole("button", {name: "Delete…"});
      await expect(rename).toHaveCSS("border-top-style", "solid");
      await expect(rename).toHaveCSS("border-top-width", "1px");
      await expect(remove).toHaveCSS("border-top-style", "solid");
      await expect.poll(async () =>
        (await remove.evaluate(el => getComputedStyle(el).color)) !==
        (await rename.evaluate(el => getComputedStyle(el).color))
      ).toBeTruthy();
      await rename.focus();
      await page.keyboard.press("Tab");
      await expect(remove).toBeFocused();
      await remove.click();
      const dialog = page.getByRole("dialog", {name: "Delete department"});
      await expect(dialog).toBeVisible();
      await expect(dialog.getByRole("button", {name: "Cancel"})).toBeFocused();
      await page.setViewportSize(mode === "lobby" ? {width: 1280, height: 900} : {width: 420, height: 900});
      expect(await dialog.evaluate(element => element.scrollWidth <= element.clientWidth + 1)).toBeTruthy();
      const confirm = dialog.getByRole("button", {name: "Delete department"});
      await expect(confirm).toBeDisabled();
      await dialog.getByRole("radio", {name: mode === "lobby" ? /Move to lobby/ : /Delete agents too/}).check();
      await dialog.screenshot({path: testInfo.outputPath(mode + ".png")});
      await dialog.getByRole("textbox").fill(name);
      await expect(confirm).toBeEnabled();
      await confirm.click();
      await expect(dialog).toHaveCount(0);
      const agents = await json<Array<{id: string; departmentId: string | null}>>("/api/agents");
      const remaining = agents.find(item => item.id === agent.id);
      if (mode === "lobby") expect(remaining?.departmentId).toBeNull();
      else expect(remaining).toBeUndefined();
    }
  } finally {
    await api.dispose();
  }
});
