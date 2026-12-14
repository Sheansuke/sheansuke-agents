import {invoke,isTauri} from "@tauri-apps/api/core";
import type {ActivityData} from "./types";

/** The saved run details as rows (read only). Both transports reach the same engine code. */
export async function dashboardActivity():Promise<ActivityData>{
  if(isTauri())return invoke<ActivityData>("dashboard_activity").catch(e=>{throw Error(String(e))});
  const r=await fetch("/api/dashboard/activity");if(!r.ok)throw Error((await r.text()).trim()||"dashboard.failed");return r.json();
}
