/** Contract findings read from ONE Git diff of ONE file. Pure text analysis: no files, no Git, no models.
 *
 *  A finding exists only when the diff shows a line that declares something public (an export, a route, a SQL statement or column) being
 *  added, removed or reworded. It says what the TEXT of the diff shows. It never says that behaviour changed, that a consumer breaks or that
 *  something is a migration. Narrow on purpose; what is not read is listed in `contractSupport` and in the screen's scope note:
 *  - only the FIRST line of a declaration is compared (a signature continued on later lines is not seen);
 *  - a member of an interface, enum, union type or SQL table is attributed to its container only when the container's own line is inside the
 *    diff context (three lines), never guessed from farther away;
 *  - no types are resolved, no aliases followed, no SQL parsed beyond statement and column lines. */
export type ContractKind="exports"|"api"|"sql";
export type ContractChange="added"|"removed"|"changed";
/** `diff`: compared with Git's base (index or HEAD). `newFile`: the file is new in Git's eyes, so everything is added and nothing was compared. */
export type ContractBasis="diff"|"newFile";
export type ContractFinding={
  id:string;path:string;kind:ContractKind;change:ContractChange;
  /** What changed, as short text: an export name, "GET /x", "users.email". */
  symbol:string;
  before?:string;after?:string;
  /** 1-based line in the file as it is now (added, changed) or as it was (removed). */
  line:number|null;lineSide:"new"|"old";
  /** Index of the hunk of the diff that holds it, so the screen can open exactly that part. */
  hunk:number;basis:ContractBasis;
};

export type DiffLine={type:"+"|"-"|" ";text:string;oldNo:number|null;newNo:number|null};
export type Hunk={header:string;section:string;lines:DiffLine[]};

/** Hunks of a unified diff of one file. Lines before the first `@@` (file headers) are ignored. */
export function parseDiff(text:string):Hunk[]{
  const hunks:Hunk[]=[];
  let current:Hunk|null=null,oldNo=0,newNo=0;
  for(const raw of text.split("\n")){
    const header=/^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@ ?(.*)$/.exec(raw);
    if(header){current={header:raw,section:header[3]??"",lines:[]};hunks.push(current);oldNo=Number(header[1]);newNo=Number(header[2]);continue}
    if(!current||raw.startsWith("\\"))continue;
    const sign=raw[0];
    if(sign==="+"){current.lines.push({type:"+",text:raw.slice(1),oldNo:null,newNo:newNo++})}
    else if(sign==="-"){current.lines.push({type:"-",text:raw.slice(1),oldNo:oldNo++,newNo:null})}
    else if(sign===" "){current.lines.push({type:" ",text:raw.slice(1),oldNo:oldNo++,newNo:newNo++})}
  }
  return hunks;
}

const extension=(path:string)=>(/\.([A-Za-z0-9]+)$/.exec(path)?.[1]??"").toLowerCase();
const EXPORT_EXT=new Set(["ts","tsx","mts","cts","js","jsx","mjs","cjs"]);
/** The kinds of contract this analysis can read in a file of that name. Empty: the file type is not read at all. */
export function contractSupport(path:string):ContractKind[]{
  const ext=extension(path);
  if(EXPORT_EXT.has(ext))return ["exports","api"];
  if(ext==="rs")return ["api"];
  if(ext==="sql")return ["sql"];
  return [];
}

const squash=(text:string)=>text.trim().replace(/\s+/g," ");
const short=(text:string)=>{const t=squash(text);return t.length>160?t.slice(0,159)+"…":t};

type Item={key:string;symbol:string;text:string;line:number|null;hunk:number};

/** Removed and added items with the same key are one thing that was reworded (when the text differs) or moved (when it does not). */
function pair(path:string,kind:ContractKind,removed:Item[],added:Item[],basis:ContractBasis):ContractFinding[]{
  const out:ContractFinding[]=[];
  const pool=new Map<string,Item[]>();
  for(const item of removed){const list=pool.get(item.key)??[];list.push(item);pool.set(item.key,list)}
  const make=(change:ContractChange,item:Item,before?:Item,after?:Item):ContractFinding=>({
    id:`${path}#${kind}:${change}:${item.key}`,path,kind,change,symbol:item.symbol,
    ...(before?{before:short(before.text)}:{}),...(after?{after:short(after.text)}:{}),
    line:change==="removed"?item.line:item.line,lineSide:change==="removed"?"old":"new",hunk:item.hunk,basis,
  });
  const seen=new Map<string,number>();
  const unique=(finding:ContractFinding)=>{const n=(seen.get(finding.id)??0)+1;seen.set(finding.id,n);return n===1?finding:{...finding,id:finding.id+"~"+n}};
  for(const item of added){
    const match=pool.get(item.key)?.shift();
    if(!match){out.push(unique(make("added",item,undefined,item)));continue}
    if(squash(match.text)!==squash(item.text))out.push(unique(make("changed",item,match,item)));
  }
  for(const list of pool.values())for(const item of list)out.push(unique(make("removed",item,item,undefined)));
  return out;
}

// ---------------------------------------------------------------------------------------------------------------
// Containers: a member line is read only inside a container whose own line is in the diff.

type Container={name:string;style:"braces"|"union"|"table";/** Indentation of the first line inside it: only lines at exactly this level are its members. */indent?:string};
type Opener=(line:string)=>Container|null;

function members(hunks:Hunk[],side:"old"|"new",open:Opener,member:(container:Container,line:string)=>{key:string;symbol:string}|null):Item[]{
  const items:Item[]=[];
  hunks.forEach((hunk,index)=>{
    let container:Container|null=null;
    for(const line of hunk.lines){
      const belongs=side==="new"?line.type!=="-":line.type!=="+";
      if(!belongs)continue;
      const text=line.text;
      const opened=open(text);
      if(opened){container=opened;continue}
      if(!container)continue;
      // A line without indentation ends the container ("}" or ")", or any new top-level line), except blank lines.
      if(text.trim()===""){continue}
      if(!/^\s/.test(text)){container=null;continue}
      const indent=/^\s*/.exec(text)?.[0]??"";
      container.indent??=indent;
      if(indent!==container.indent)continue;
      const wanted=side==="new"?line.type==="+":line.type==="-";
      if(!wanted)continue;
      const found=member(container,text);
      if(found)items.push({key:found.key,symbol:found.symbol,text,line:side==="new"?line.newNo:line.oldNo,hunk:index});
    }
  });
  return items;
}

// ---------------------------------------------------------------------------------------------------------------
// Exports (TypeScript and JavaScript)

const EXPORT_DECL=/^export\s+(?:declare\s+)?(?:default\s+)?(?:abstract\s+)?(?:async\s+)?(function\*?|class|interface|type|enum|const\s+enum|const|let|var)\s+([A-Za-z_$][\w$]*)/;
const REEXPORT=/^export\s+(?:type\s+)?\{([^}]*)\}/;
const EXPORT_DEFAULT=/^export\s+default\s+(?!(?:async\s+)?(?:function|class|abstract)\b)/;

function exportItems(hunks:Hunk[],type:"+"|"-"):Item[]{
  const items:Item[]=[];
  hunks.forEach((hunk,index)=>{for(const line of hunk.lines){
    if(line.type!==type)continue;
    const text=line.text.trim(),lineNo=type==="+"?line.newNo:line.oldNo;
    const decl=EXPORT_DECL.exec(text);
    if(decl){items.push({key:"export:"+decl[2],symbol:decl[2],text,line:lineNo,hunk:index});continue}
    const names=REEXPORT.exec(text);
    if(names){
      for(const raw of names[1].split(",")){const name=raw.trim().split(/\s+as\s+/).pop()?.trim();if(name)items.push({key:"export:"+name,symbol:name,text,line:lineNo,hunk:index})}
      continue;
    }
    if(EXPORT_DEFAULT.test(text))items.push({key:"export:default",symbol:"default",text,line:lineNo,hunk:index});
  }});
  return items;
}

const TS_OPEN:Opener=line=>{
  const m=/^export\s+(?:declare\s+)?(?:const\s+)?(interface|enum|type)\s+([A-Za-z_$][\w$]*)/.exec(line);
  if(!m)return null;
  if(m[1]==="type"){
    if(/=\s*\{\s*$/.test(line))return {name:m[2],style:"braces"};
    if(/=\s*$/.test(line))return {name:m[2],style:"union"};
    return null;
  }
  return /\{\s*$/.test(line)?{name:m[2],style:"braces"}:null;
};
const TS_MEMBER=(container:Container,line:string)=>{
  if(container.style==="union"){
    const m=/^\s+\|\s*(.+?)\s*$/.exec(line);
    return m?{key:`${container.name} | ${squash(m[1])}`,symbol:`${container.name} | ${short(m[1])}`}:null;
  }
  const m=/^\s+(?:readonly\s+)?(?:["']([^"']+)["']|([A-Za-z_$][\w$]*))\??\s*(?::|\(|=|,|$)/.exec(line);
  const name=m?.[1]??m?.[2];
  return name?{key:`${container.name}.${name}`,symbol:`${container.name}.${name}`}:null;
};

// ---------------------------------------------------------------------------------------------------------------
// API routes

const EXPRESS=/\b(?:app|router|server|api|[A-Za-z_$][\w$]*Router)\.(get|post|put|patch|delete|all|head|options)\(\s*(['"`])([^'"`]+)\2/i;
const AXUM=/\.route\(\s*"([^"]+)"\s*,\s*(.*)$/;
const AXUM_METHOD=/\b(get|post|put|patch|delete|head|options)\s*\(/g;

function routeItems(hunks:Hunk[],type:"+"|"-",path:string):Item[]{
  const items:Item[]=[];
  const rust=extension(path)==="rs";
  hunks.forEach((hunk,index)=>{for(const line of hunk.lines){
    if(line.type!==type)continue;
    const text=line.text.trim(),lineNo=type==="+"?line.newNo:line.oldNo;
    if(text.startsWith("//"))continue;
    if(rust){
      const m=AXUM.exec(text);
      if(m)items.push({key:"route:"+m[1],symbol:"ROUTE "+m[1],text,line:lineNo,hunk:index});
      continue;
    }
    const m=EXPRESS.exec(text);
    if(m){const method=m[1].toUpperCase();items.push({key:`route:${method} ${m[3]}`,symbol:`${method} ${m[3]}`,text,line:lineNo,hunk:index})}
  }});
  return items;
}

// ---------------------------------------------------------------------------------------------------------------
// SQL statements and columns. Every finding is a LINE of SQL; whether the file is a migration is not something a name or a line proves.

const SQL_STATEMENT=/^\s*(create\s+(?:or\s+replace\s+)?(?:unique\s+)?(table|index|view|trigger)(?:\s+if\s+not\s+exists)?|alter\s+table(?:\s+if\s+exists)?|drop\s+(table|index|view|trigger)(?:\s+if\s+exists)?)\s+([\w."`\[\]]+)/i;
function sqlItems(hunks:Hunk[],type:"+"|"-"):Item[]{
  const items:Item[]=[];
  hunks.forEach((hunk,index)=>{for(const line of hunk.lines){
    if(line.type!==type)continue;
    const m=SQL_STATEMENT.exec(line.text);
    if(!m)continue;
    const text=squash(line.text.replace(/\s*(?:\(|;)\s*$/,"")),lineNo=type==="+"?line.newNo:line.oldNo;
    const create=/^create/i.test(m[1]);
    // A CREATE statement is identified by its object, so rewording its header is one change; ALTER and DROP are identified by their whole text.
    const key=create?`sql:create:${(m[2]??"").toLowerCase()}:${m[4].replace(/["`\[\]]/g,"").toLowerCase()}`:"sql:"+text.toLowerCase();
    items.push({key,symbol:text.length>80?text.slice(0,79)+"…":text,text:line.text,line:lineNo,hunk:index});
  }});
  return items;
}
const SQL_OPEN:Opener=line=>{
  const m=/^\s*create\s+(?:or\s+replace\s+)?table(?:\s+if\s+not\s+exists)?\s+([\w."`\[\]]+)\s*\(\s*$/i.exec(line);
  return m?{name:m[1].replace(/["`\[\]]/g,""),style:"table"}:null;
};
const SQL_RESERVED=/^(primary|foreign|unique|constraint|check|key|index|exclude)\b/i;
const SQL_MEMBER=(container:Container,line:string)=>{
  const m=/^\s+(["`\[]?[A-Za-z_][\w]*["`\]]?)\s+[A-Za-z]/.exec(line);
  if(!m||SQL_RESERVED.test(m[1]))return null;
  const column=m[1].replace(/["`\[\]]/g,"");
  return {key:`sql:column:${container.name.toLowerCase()}.${column.toLowerCase()}`,symbol:`${container.name}.${column}`};
};

// ---------------------------------------------------------------------------------------------------------------

/** Findings for one file from its Git diff (`unified` text, any number of hunks). A file the analysis does not read yields none. */
export function detectContracts(path:string,diffText:string,basis:ContractBasis="diff"):ContractFinding[]{
  const kinds=contractSupport(path);
  if(!kinds.length)return [];
  const hunks=parseDiff(diffText);
  if(!hunks.length)return [];
  const out:ContractFinding[]=[];
  if(kinds.includes("exports")){
    out.push(...pair(path,"exports",[...exportItems(hunks,"-"),...members(hunks,"old",TS_OPEN,TS_MEMBER)],[...exportItems(hunks,"+"),...members(hunks,"new",TS_OPEN,TS_MEMBER)],basis));
  }
  if(kinds.includes("api"))out.push(...pair(path,"api",routeItems(hunks,"-",path),routeItems(hunks,"+",path),basis));
  if(kinds.includes("sql"))out.push(...pair(path,"sql",[...sqlItems(hunks,"-"),...members(hunks,"old",SQL_OPEN,SQL_MEMBER)],[...sqlItems(hunks,"+"),...members(hunks,"new",SQL_OPEN,SQL_MEMBER)],basis));
  return out.sort((a,b)=>(a.hunk-b.hunk)||((a.line??0)-(b.line??0)));
}

/** The part of a diff around one hunk, for showing exactly where a finding comes from. */
export function hunkText(diffText:string,index:number):string|null{
  const hunk=parseDiff(diffText)[index];
  return hunk?[hunk.header,...hunk.lines.map(l=>l.type+l.text)].join("\n"):null;
}
