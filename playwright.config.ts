import {defineConfig} from "@playwright/test";

const token="playwright-fixture-token-not-a-secret";
const port=Number(process.env.SHEANSUKE_TEST_PORT??4380);
const baseURL="http://127.0.0.1:"+port+"/";

export default defineConfig({
  testDir:"./tests/e2e",
  fullyParallel:false,
  workers:1,
  reporter:"list",
  timeout:30_000,
  expect:{timeout:8_000},
  use:{baseURL,locale:"en-US",headless:true,viewport:{width:1440,height:1000},animations:"disabled",trace:"retain-on-failure"},
  webServer:{
    command:"node scripts/e2e/start-server.mjs",
    url:baseURL,
    timeout:120_000,
    reuseExistingServer:false,
    env:{SHEANSUKE_WEB_PORT:String(port),SHEANSUKE_WEB_TOKEN:token,SHEANSUKE_NO_BROWSER:"1"},
  },
});
