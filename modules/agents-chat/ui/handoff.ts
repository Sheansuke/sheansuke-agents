/** Ordered flows ask each agent (except the last) to end its reply with a "HANDOFF:" section of instructions for the
 * next agents. The chat folds it; the next agents still receive the whole reply (the engine never cuts it). */
export type HandoffSplit={body:string;handoff:string|null};

/** "HANDOFF:", "**HANDOFF:**", "## Handoff:" … at the start of a line; text after the colon on that line counts too. */
const MARKER=/^[ \t]*(?:#{1,6}[ \t]*)?[*_]{0,3}handoff[ \t]*:[*_]{0,3}[ \t]*(.*)$/i;

export function splitHandoff(text:string):HandoffSplit{
  const lines=text.replace(/\r\n/g,"\n").split("\n");
  let fence=false,at=-1;
  lines.forEach((line,i)=>{if(/^\s*(```|~~~)/.test(line))fence=!fence;else if(!fence&&MARKER.test(line))at=i});
  if(at<0)return {body:text,handoff:null};
  const rest=[lines[at].match(MARKER)![1],...lines.slice(at+1)].join("\n").replace(/^\s*\n/,"").trim();
  const body=lines.slice(0,at).join("\n").trimEnd();
  if(!rest||!body.trim())return {body:text,handoff:null};
  return {body,handoff:rest};
}
