import type {Language} from "../../../web/types";

const en={
  panel:"Bottom panel",terminalTab:"Terminal",outputTab:"Output",collapse:"Collapse panel",expand:"Expand panel",resize:"Resize bottom panel",
  terminals:"Terminals",newTerminal:"New terminal",shell:"Shell",open:"Open",noShells:"No shells were found on this machine.",
  empty:"No terminal is open. Terminals keep running while you switch department and close when the app closes.",
  rename:"Rename",renameHint:"Double-click or F2 to rename",close:"Close terminal",closeNamed:(name:string)=>`Close ${name}`,save:"Save",cancel:"Cancel",
  ended:(code:number|null|undefined)=>code===null||code===undefined?"ended":`ended (code ${code})`,
  endedLine:(code:number|null|undefined)=>`[The shell ended${code===null||code===undefined?"":` with code ${code}`}. Close this terminal or open a new one.]`,
  reconnecting:"Reconnecting…",disconnected:"The connection to this terminal was lost.",retry:"Reconnect",
  startsIn:(cwd:string)=>`Started in ${cwd}`,loading:"Loading terminals…",
  logActions:"Log of the selected tab",copyLog:"Copy log",downloadLog:"Download .log",
  logHint:"Only the selected tab (Output, or the selected terminal) as it is now. It may contain secrets: review it before sharing.",
  logCopied:"Log copied",logDownloaded:"Log downloaded",logFailed:"The log could not be created.",noTerminalToExport:"No terminal is open.",
  errors:{
    "terminal.tooMany":"You reached the limit of open terminals. Close one to open another.",
    "terminal.unknownShell":"That shell is no longer available.",
    "terminal.invalidName":"Use 1 to 40 characters without control characters.",
    "terminal.notFound":"That terminal no longer exists.",
    "terminal.openFailed":"The terminal could not be opened.",
    "terminal.startFailed":"The shell could not be started.",
  } as Record<string,string>,
  unknownError:"Something went wrong with the terminal.",
};
const es:typeof en={
  panel:"Panel inferior",terminalTab:"Terminal",outputTab:"Output",collapse:"Contraer panel",expand:"Expandir panel",resize:"Cambiar el alto del panel inferior",
  terminals:"Terminales",newTerminal:"Nueva terminal",shell:"Shell",open:"Abrir",noShells:"No se encontró ningún shell en esta máquina.",
  empty:"No hay ninguna terminal abierta. Las terminales siguen funcionando al cambiar de departamento y se cierran al cerrar la app.",
  rename:"Renombrar",renameHint:"Doble clic o F2 para renombrar",close:"Cerrar terminal",closeNamed:(name:string)=>`Cerrar ${name}`,save:"Guardar",cancel:"Cancelar",
  ended:(code:number|null|undefined)=>code===null||code===undefined?"terminada":`terminada (código ${code})`,
  endedLine:(code:number|null|undefined)=>`[El shell terminó${code===null||code===undefined?"":` con código ${code}`}. Cierra esta terminal o abre otra.]`,
  reconnecting:"Reconectando…",disconnected:"Se perdió la conexión con esta terminal.",retry:"Reconectar",
  startsIn:(cwd:string)=>`Inició en ${cwd}`,loading:"Cargando terminales…",
  logActions:"Registro de la pestaña seleccionada",copyLog:"Copiar registro",downloadLog:"Descargar .log",
  logHint:"Solo la pestaña seleccionada (Output, o la terminal seleccionada) tal como está ahora. Puede contener secretos: revísalo antes de compartirlo.",
  logCopied:"Registro copiado",logDownloaded:"Registro descargado",logFailed:"No se pudo crear el registro.",noTerminalToExport:"No hay ninguna terminal abierta.",
  errors:{
    "terminal.tooMany":"Llegaste al límite de terminales abiertas. Cierra una para abrir otra.",
    "terminal.unknownShell":"Ese shell ya no está disponible.",
    "terminal.invalidName":"Usa de 1 a 40 caracteres, sin caracteres de control.",
    "terminal.notFound":"Esa terminal ya no existe.",
    "terminal.openFailed":"No se pudo abrir la terminal.",
    "terminal.startFailed":"No se pudo iniciar el shell.",
  },
  unknownError:"Algo falló con la terminal.",
};
export const terminalText=(language:Language)=>language==="es"?es:en;
export type TerminalText=typeof en;
export function errorText(error:unknown,text:TerminalText):string{
  const code=(error instanceof Error?error.message:String(error)).trim();
  return text.errors[code]??text.unknownError;
}
