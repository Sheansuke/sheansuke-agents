import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const token="playwright-fixture-token-not-a-secret";
let api:APIRequestContext;

async function isolateProviders(page:Page){
  await page.route("**/*",async route=>{
    const url=new URL(route.request().url());
    if(url.origin!==origin)return route.abort();
    if(url.pathname==="/api/providers"||url.pathname.startsWith("/api/models/")||url.pathname.startsWith("/api/usage/"))
      return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname==="/api/chat"||url.pathname==="/api/chat/steer")
      return route.fulfill({status:503,body:"Real provider calls are disabled in Playwright."});
    return route.continue();
  });
}

test.beforeAll(async()=>{
  api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":token}});
});
test.afterAll(async()=>{await api?.dispose()});

test("the local web page sets security headers and protects the API by token, host and origin",async({page})=>{
  await isolateProviders(page);
  const response=await page.goto("/?token="+token);
  expect(response?.status()).toBe(200);
  expect(page.url()).not.toContain("token=");
  const csp=response!.headers()["content-security-policy"];
  expect(csp).toContain("script-src 'self'");
  expect(csp).toContain("object-src 'none'");
  expect(csp).toContain("base-uri 'self'");
  expect(csp).toContain("frame-ancestors 'none'");
  expect(csp).toContain("ws://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380"));
  expect(response!.headers()["x-content-type-options"]).toBe("nosniff");
  expect(response!.headers()["x-frame-options"]).toBe("DENY");
  expect(response!.headers()["referrer-policy"]).toBe("no-referrer");
  expect(response!.headers()["cross-origin-resource-policy"]).toBe("same-origin");

  const denied=await playwrightRequest.newContext({baseURL:origin});
  const noToken=await denied.get("/api/departments");
  expect(noToken.status()).toBe(401);
  expect(noToken.headers()["cache-control"]).toBe("no-store");
  await denied.dispose();

  const authorized=await api.get("/api/departments");
  expect(authorized.status()).toBe(200);
  expect(authorized.headers()["cache-control"]).toBe("no-store");

  const foreignHost=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":token,Host:"attacker.example"}});
  expect((await foreignHost.get("/api/departments")).status()).toBe(403);
  await foreignHost.dispose();

  const foreignOrigin=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":token,Origin:"http://attacker.example"}});
  expect((await foreignOrigin.get("/api/departments")).status()).toBe(403);
  await foreignOrigin.dispose();
});

test("MCP settings rejects remote HTTP and accepts HTTPS and loopback HTTP without connecting",async({page})=>{
  await isolateProviders(page);
  await page.goto("/?token="+token);
  await page.getByRole("button",{name:"Settings",exact:true}).click();
  const settings=page.getByRole("dialog",{name:"Settings"});
  await settings.getByRole("navigation",{name:"Settings"}).getByRole("button",{name:"MCPs",exact:true}).click();

  const add=async(name:string,url:string)=>{
    const form=page.locator("form.mcp-form:not(.ib-create):not(.mcp-import)");
    if(!(await form.isVisible()))await settings.getByRole("button",{name:/Add server|Añadir servidor/}).click();
    await form.locator("input[id^='mcp-name-']").fill(name);
    await form.locator("select[id^='mcp-type-']").selectOption("http");
    await form.locator("input[id^='mcp-url-']").fill(url);
    await form.locator("button[type='submit']").click();
    return form;
  };

  const rejected=await add("e2e-remote-http","http://example.invalid/mcp");
  await expect(rejected.getByRole("alert")).toContainText(/HTTPS.*(localhost|loopback)|HTTPS.*localhost/);
  await expect(page.locator("li.mcp-card")).toHaveCount(0);

  await add("e2e-remote-https","https://example.invalid/mcp");
  await expect(page.locator("li.mcp-card").filter({hasText:"e2e-remote-https"})).toBeVisible();
  await add("e2e-loopback-http","http://127.0.0.1:4399/mcp");
  await expect(page.locator("li.mcp-card").filter({hasText:"e2e-loopback-http"})).toBeVisible();
  await expect(page.locator("li.mcp-card")).toHaveCount(2);
  // The server cards remain disabled; this E2E never asks the engine to contact either endpoint.
  await expect(page.locator("li.mcp-card").filter({hasText:"e2e-remote-https"}).getByText(/Disabled|Desactivado/,{exact:true})).toBeVisible();
  await expect(page.locator("li.mcp-card").filter({hasText:"e2e-loopback-http"}).getByText(/Disabled|Desactivado/,{exact:true})).toBeVisible();
});
