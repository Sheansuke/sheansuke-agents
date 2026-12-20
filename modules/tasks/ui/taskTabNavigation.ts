/** Pure logic of the task detail tabs (no React). Tests: node --experimental-strip-types --test modules/tasks/ui/taskTabs.test.ts */
export type TaskTab="summary"|"changes"|"impact"|"delivery"|"acceptance"|"execution";
export const TASK_TABS:readonly TaskTab[]=["summary","changes","impact","delivery","acceptance","execution"];

/** The tab a navigation key moves to, or null when the key is not one of the tablist's. Arrows wrap; Home and End jump to the ends. */
export function tabAfterKey<T extends string>(tabs:readonly T[],current:T,key:string):T|null{
  const at=tabs.indexOf(current);
  if(at<0||tabs.length===0)return null;
  switch(key){
    case "ArrowRight":case "ArrowDown":return tabs[(at+1)%tabs.length];
    case "ArrowLeft":case "ArrowUp":return tabs[(at-1+tabs.length)%tabs.length];
    case "Home":return tabs[0];
    case "End":return tabs[tabs.length-1];
    default:return null;
  }
}
