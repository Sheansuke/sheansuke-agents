import {mkdir} from "node:fs/promises";
import {join} from "node:path";
import {expect,request as playwrightRequest,test} from "@playwright/test";

test("command policy explains automatic scope and remains department specific",async({page})=>{
  const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
  const token="playwright-fixture-token-not-a-secret";
  const api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":token}});
  const ids:string[]=[];
  async function call<T>(path:string,method="GET",data?:unknown):Promise<T>{
    const r=await api.fetch(path,{method,data});
    if(!r.ok())throw Error(`${method} ${path}: ${r.status()}`);
    return r.json() as Promise<T>;
  }
  try{
    for(const name of ["Policy fixture A","Policy fixture B"])ids.push((await call<{id:string}>("/api/departments","POST",{name})).id);
    await call("/api/departments/active","PUT",{departmentId:ids[0]});
    await page.route("**/*",route=>{
      const url=new URL(route.request().url());
      if(url.origin!==origin||url.pathname==="/api/chat"||url.pathname==="/api/chat/steer")return route.abort();
      if(url.pathname==="/api/providers"||url.pathname.startsWith("/api/models/")||url.pathname.startsWith("/api/usage/"))return route.fulfill({json:[]});
      return route.continue();
    });
    await page.goto("/?token="+token);
    await page.getByRole("button",{name:"Open file explorer"}).click();
    const explorer=page.locator("#file-explorer");
    const tab=explorer.getByRole("tab",{name:"Commands"});
    await tab.press("Enter");
    const mode=explorer.getByLabel("Department permissions");
    await expect(mode).toHaveValue("ask");
    await expect(explorer.getByText("Automatic permits only fixed Git queries.",{exact:false})).toBeVisible();
    await explorer.getByText("Automatic mode scope").press("Enter");
    await expect(explorer.getByText(/git branch --show-current/)).toBeVisible();
    await mode.selectOption("auto");
    await expect.poll(()=>call(`/api/departments/${ids[0]}/command-mode`)).toBe("auto");
    expect(await call(`/api/departments/${ids[1]}/command-mode`)).toBe("ask");
    const evidence=process.env.SHEANSUKE_EVIDENCE_DIR;
    if(evidence){await mkdir(evidence,{recursive:true});await explorer.screenshot({path:join(evidence,"command-policy-light.png")});}
    await page.setViewportSize({width:420,height:900});
    await page.evaluate(()=>localStorage.setItem("department-theme","dark"));
    await page.reload();
    await page.getByRole("button",{name:"Open file explorer"}).click();
    await tab.press("Enter");
    await expect(mode).toHaveValue("auto");
    await expect(page.locator("html")).toHaveAttribute("data-theme","dark");
    if(evidence)await explorer.screenshot({path:join(evidence,"command-policy-dark-narrow.png")});
    await mode.selectOption("ask");
    await expect.poll(()=>call(`/api/departments/${ids[0]}/command-mode`)).toBe("ask");
  }finally{
    await api.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
    for(const id of ids)await api.fetch(`/api/departments/${id}`,{method:"DELETE"}).catch(()=>{});
    await api.dispose();
  }
});
