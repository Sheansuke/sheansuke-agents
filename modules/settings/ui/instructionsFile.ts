/** Rules for importing an agent's instructions from a dropped Markdown file (same limits the engine applies on save). */

/** Characters as the engine counts them (Unicode code points, after normalizing line ends). */
export const normalizeText=(text:string)=>text.replace(/\r\n?/g,"\n").trim();
export const countText=(text:string)=>Array.from(normalizeText(text)).length;

export const isMarkdownName=(name:string)=>/\.(md|markdown)$/i.test(name.trim());

export type DropCheck="ok"|"none"|"many"|"notMarkdown"|"tooBig";
/** A UTF-8 character takes at most 4 bytes: a file larger than that cannot fit the limit, so it is never read. */
export function checkDroppedMarkdown(files:{name:string;size:number}[],maxChars:number):DropCheck{
  if(files.length===0)return "none";
  if(files.length>1)return "many";
  if(!isMarkdownName(files[0].name))return "notMarkdown";
  if(files[0].size>maxChars*4+3)return "tooBig";
  return "ok";
}

export type Decoded={ok:true;text:string}|{ok:false;reason:"notUtf8"|"invalid"|"empty"};
/** UTF-8 text without a BOM. Control characters other than line ends and tabs are refused, like the engine does. */
export function decodeMarkdown(bytes:ArrayBuffer|Uint8Array):Decoded{
  let raw:string;
  try{raw=new TextDecoder("utf-8",{fatal:true}).decode(bytes)}catch{return {ok:false,reason:"notUtf8"}}
  const text=normalizeText(raw.replace(/^﻿/,""));
  if(/[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F-\u009F]/.test(text))return {ok:false,reason:"invalid"};
  if(!text)return {ok:false,reason:"empty"};
  return {ok:true,text};
}

/** The new text when the file is applied over what is written: replace it or add the file after it. */
export function combineInstructions(current:string,incoming:string,mode:"replace"|"append"){
  const base=normalizeText(current);
  return mode==="replace"||!base?normalizeText(incoming):`${base}\n\n${normalizeText(incoming)}`;
}
