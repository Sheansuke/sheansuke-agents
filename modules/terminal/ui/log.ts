/** The bottom panel's "Copy log" / "Download .log": the SELECTED tab only (Output, or the selected terminal), as
 * plain text with a short header (pure, unit-tested). */
export type LogTerminal={name:string;shellName:string;cwd:string;running:boolean;exitCode?:number|null;text:string};
export type LogOutputLine={time:number;text:string};

const pad=(n:number)=>String(n).padStart(2,"0");
/** Local date and time: 2026-12-06 21:30:05. */
export const stamp=(ms:number)=>{const d=new Date(ms);return `${d.getFullYear()}-${pad(d.getMonth()+1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`};
/** Letters, digits and dashes only, so the name is valid on every file system. */
export const slug=(text:string,fallback:string)=>text.normalize("NFD").replace(/[\u0300-\u036f]/g,"").toLowerCase().replace(/[^a-z0-9]+/g,"-").replace(/^-+|-+$/g,"").slice(0,40)||fallback;
/** output-<department>-2026-12-06_21-30-05.log / terminal-<name>-….log */
export const logFileName=(kind:"output"|"terminal",name:string,ms:number)=>`${kind}-${slug(name,kind==="output"?"all":"shell")}-${stamp(ms).replace(" ","_").replace(/:/g,"-")}.log`;

const words={
  en:{at:"Taken",local:"local time",secrets:"It may contain secrets (tokens, passwords, paths): review it before sharing.",
    output:(scope:string,n:number)=>`Sheansuke Agents — Output (${scope}) — ${n} ${n===1?"entry":"entries"} since the app opened`,dropped:"(older entries were dropped: Output keeps the newest 2,000)",noOutput:"(no entries)",
    terminal:(t:LogTerminal)=>`Sheansuke Agents — Terminal "${t.name}" — ${t.shellName} — ${t.cwd} — ${t.running?"running":t.exitCode==null?"ended":`ended (code ${t.exitCode})`}`,
    limit:"(the terminal keeps its newest 3,000 lines)",empty:"(empty)"},
  es:{at:"Tomado",local:"hora local",secrets:"Puede contener secretos (tokens, contraseñas, rutas): revísalo antes de compartirlo.",
    output:(scope:string,n:number)=>`Sheansuke Agents — Output (${scope}) — ${n} ${n===1?"entrada":"entradas"} desde que se abrió la app`,dropped:"(se descartaron entradas antiguas: Output guarda las 2000 más recientes)",noOutput:"(sin entradas)",
    terminal:(t:LogTerminal)=>`Sheansuke Agents — Terminal «${t.name}» — ${t.shellName} — ${t.cwd} — ${t.running?"en curso":t.exitCode==null?"terminada":`terminada (código ${t.exitCode})`}`,
    limit:"(la terminal guarda sus 3000 líneas más recientes)",empty:"(vacía)"},
};

export function outputLog({now,es,scope,output,dropped}:{now:number;es:boolean;scope:string;output:LogOutputLine[];dropped:boolean}):string{
  const w=es?words.es:words.en;
  const out=[w.output(scope,output.length),`${w.at}: ${stamp(now)} (${w.local}). ${w.secrets}`,""];
  if(dropped)out.push(w.dropped);
  if(!output.length)out.push(w.noOutput);
  for(const line of output)out.push(`${stamp(line.time)}  ${line.text.replace(/\r?\n/g," ")}`);
  return out.join("\n")+"\n";
}
export function terminalLog({now,es,terminal}:{now:number;es:boolean;terminal:LogTerminal}):string{
  const w=es?words.es:words.en;
  const body=terminal.text.trim()?terminal.text.replace(/\r\n/g,"\n"):w.empty;
  return [w.terminal(terminal),`${w.at}: ${stamp(now)} (${w.local}). ${w.secrets} ${w.limit}`,"",body].join("\n")+"\n";
}
