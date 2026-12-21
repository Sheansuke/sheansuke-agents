/** Pure logic of the visual artifacts of Acceptance (no React). The engine verifies and links; this only words, sizes and splits.
 *  Tests: node --experimental-strip-types --test modules/tasks/ui/artifactView.test.ts */
import type {ArtifactStaleReason,TaskArtifact} from "./types";

/** The formats and size the engine accepts (it checks the real content again; this only avoids sending a file that cannot be stored). */
export const ARTIFACT_ACCEPT="image/png,image/jpeg,image/webp,image/gif";
export const MAX_ARTIFACT_BYTES=8*1024*1024;

export type ArtifactProblem="tooLarge"|"unsupportedFormat"|"imageTooBig"|"invalidImage"|"empty"|"limit"|"unavailable"|"sourceChanged"|"altered"|"notFound"|"evidenceChanged"|"unknownCriterion"|"failed";
const KNOWN:readonly ArtifactProblem[]=["tooLarge","unsupportedFormat","imageTooBig","invalidImage","empty","limit","unavailable","sourceChanged","altered","notFound","unknownCriterion"];
/** Which problem an engine error is (the message carries a stable `artifact.*` / `acceptance.*` code). */
export function artifactProblem(error:unknown):ArtifactProblem{
  const text=String(error instanceof Error?error.message:error);
  if(text.includes("acceptance.evidenceChanged"))return "evidenceChanged";
  if(text.includes("acceptance.unknownCriterion"))return "unknownCriterion";
  return KNOWN.find(k=>text.includes(`artifact.${k}`))??"failed";
}

/** Checks a chosen file before reading it: the engine is the authority, but a file over the limit is not worth sending. */
export function localProblem(file:Pick<File,"size"|"type">):ArtifactProblem|null{
  if(file.size===0)return "empty";
  if(file.size>MAX_ARTIFACT_BYTES)return "tooLarge";
  return ARTIFACT_ACCEPT.split(",").includes(file.type)?null:"unsupportedFormat";
}

/** The base64 of a data URL (what the engine takes), without the prefix. */
export function base64Of(dataUrl:string):string{const at=dataUrl.indexOf(",");return at<0?"":dataUrl.slice(at+1)}
export function readAsBase64(file:Blob):Promise<string>{
  return new Promise((resolve,reject)=>{
    const reader=new FileReader();
    reader.onload=()=>typeof reader.result==="string"?resolve(base64Of(reader.result)):reject(new Error("read"));
    reader.onerror=()=>reject(new Error("read"));
    reader.readAsDataURL(file);
  });
}

export function formatBytes(bytes:number):string{
  if(bytes<1024)return `${bytes} B`;
  if(bytes<1024*1024)return `${(bytes/1024).toFixed(bytes<10*1024?1:0)} KB`;
  return `${(bytes/1024/1024).toFixed(1)} MB`;
}
export const dimensions=(a:Pick<TaskArtifact["verified"],"width"|"height">)=>`${a.width}×${a.height}`;

/** Current images first, stale ones after (kept visible so the user sees why a review changed). */
export function orderArtifacts(items:readonly TaskArtifact[]):TaskArtifact[]{
  return [...items.filter(a=>a.validity!=="stale"),...items.filter(a=>a.validity==="stale")];
}
/** Images of the task that this criterion does not use yet, to offer as "link an existing image". */
export function linkable(unlinked:readonly TaskArtifact[]):TaskArtifact[]{return unlinked.filter(a=>!a.removed)}
export const staleReasons:readonly ArtifactStaleReason[]=["removed","criterionChanged","retried","fileUndone","fileGone"];
