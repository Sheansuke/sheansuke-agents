import {useDataChanged} from "../../../web/dataChanged";
import React,{useCallback,useEffect,useRef,useState} from "react";
import type {DepartmentAgent,DepartmentInfo,Language} from "../../../web/types";
import {departmentDisplayName} from "../../../web/i18n";
import {useFileDrop} from "../../../web/useFileDrop";
import * as api from "./api";
import {checkDroppedZip,checkSkill,choiceProblems,cleanBody,cleanDescription,countChars,defaultChoices,deliverySummary,formatBytes,hasExecutables,MAX_ZIP_BYTES,originKind,problemsByOrigin,resources,suggestSkillName,
  type AgentSkill,type AgentSkills,type ImportChoice,type ImportPreview,type SkillCheck,type SkillFiles,type SkillInput} from "./rules";

const n=(value:number,language:Language)=>value.toLocaleString(language);
const copy={
  en:{of:"Skills of",ofDepartment:"Department skills:",close:"Close",
    departmentHint:"Shared by every agent of this department. They live in the department folder (.agents\\skills). Each agent can switch them off in its own skills panel, and an agent's own skill with the same name wins over these.",
    departmentEmpty:"This department has no skills of its own yet.",departmentLimit:(max:number)=>`Limit reached: ${max} skills per department.`,
    readOnly:"Read only",readOnlyTitle:"Skills of assigned folders: read only. The app never changes your files.",
    readOnlyNotice:"Skills of assigned folders: read only; the app does not modify your files. They come from .agents\\skills inside each folder assigned to the department and guide the agents: only keep folders whose content you trust. To change one, edit its SKILL.md in that folder.",
    folderSkillsTitle:"From assigned folders",departmentSkillsTitle:"Of the department",
    editedInDepartment:"Edited in the department settings (Configure).",
    viewContent:"View content",truncated:"Content longer than the app's editor allows: only its start is shown and it cannot be edited here (edit its SKILL.md).",
    promote:"Promote to department skill",promoted:(name:string)=>`“${name}” copied to the department: every agent there receives it. This agent keeps its own copy, which still wins for it (delete or switch it off to use the department one).`,
    copyToAgent:"Copy to agent…",copyToAgentTitle:(name:string)=>`Copy “${name}” to an agent`,
    confirmDeleteDepartment:(name:string)=>`Delete the department skill “${name}”? No agent of the department will receive it any more. It is moved to the app's trash folder (.sheansukeagents\\trash).`,
    problemsAt:{agent:"Agent's own skills",department:"Department folder",folder:"Assigned folder"} as Record<string,string>,
    reload:"Reload",
    hint:"Reusable know-how: a name, when to use it and its content (SKILL.md format).",
    howTitle:"How do they reach the agent?",
    delivery:(budget:string)=>`For now the agent receives the list and the SKILL.md content of its active skills on every turn, within this limit: ${budget} (other files of the skill are stored but not sent). Skills that do not fit go as name and description only, or are not sent. Later, when agents can read files, they will load a skill only when they need it.`,
    used:(used:string,budget:string)=>`${used} of ${budget} characters used per turn`,usedNoLimit:(used:string)=>`${used} characters used per turn (no limit)`,
    noLimit:"no limit",charsUnit:"characters",
    planTitle:"What this agent receives each turn",planFull:"Sent whole",planCatalog:"Name and description only (content did not fit)",planOmitted:"Not sent at all (not even the name fit)",planNone:"none",
    planWarn:"Every skill that is not sent whole is listed above: nothing is dropped silently.",changeLimit:"Change the limit in Settings âº Agents.",
    loading:"Loading skills…",empty:"This agent has no skills yet (its own, its department's or its folders').",
    add:"New skill",limitReached:(max:number)=>`Limit reached: ${max} skills per agent.`,
    origin:{agent:"Agent",department:"Department",folder:"Folder"} as Record<string,string>,
    active:"Active",off:"Off",shadowed:(by:string)=>`Replaced by the ${by} skill with the same name`,
    full:"Sent whole",catalogOnly:"Name and description only (content over the budget)",omitted:"Not sent (over the budget)",
    chars:(v:string)=>`${v} characters`,
    enable:"Switch on",disable:"Switch off",switchLabel:(name:string)=>`Skill ${name} active`,
    edit:"Edit",copyTo:"Copy to…",remove:"Delete",
    confirmDelete:(name:string)=>`Delete the skill “${name}”? It is moved to the app's trash folder (.sheansukeagents\\trash).`,cancel:"Cancel",
    copyTitle:(name:string)=>`Copy “${name}” to another agent`,copyTarget:"Agent",copyHint:"The copy is independent: later changes are not synced.",copyButton:"Copy",noTargets:"There are no other agents.",
    lobby:"Lobby",
    newTitle:"New skill",editTitle:(name:string)=>`Edit “${name}”`,
    name:"Name",nameHint:"Lowercase letters, numbers and hyphens (for example: review-code). Up to 64.",
    description:"Description",descriptionHint:"What it does and when to use it: the agent decides from this text.",
    content:"Content",contentPlaceholder:"# Steps\n1. …\n\n# Examples\n…",
    count:(v:number,max:number)=>`${v.toLocaleString("en")} / ${max.toLocaleString("en")}`,
    save:"Save skill",saving:"Saving…",discard:"Discard",shortcut:"Ctrl+Enter saves.",unsaved:"Unsaved changes",
    confirmClose:"You have unsaved changes in the skill.",discardClose:"Discard and close",keepEditing:"Keep editing",
    created:(name:string)=>`Skill “${name}” created. It applies from the next message or step.`,saved:(name:string)=>`Skill “${name}” saved.`,
    deleted:(name:string)=>`Skill “${name}” moved to the trash.`,copied:(name:string,to:string)=>`“${name}” copied to ${to}.`,
    switched:(name:string,on:boolean)=>`Skill “${name}” ${on?"switched on":"switched off"}.`,
    problemsTitle:"Folders that could not be read as skills",
    errors:{"skill.invalidName":"Use only lowercase letters, numbers and single hyphens, without a hyphen at the start or end.","skill.nameTaken":"There is already a skill with that name here.",
      "skill.descriptionRequired":"Write a description.","skill.descriptionTooLong":"The description is too long.","skill.bodyRequired":"Write the content of the skill.","skill.bodyTooLong":"The content is too long.",
      "skill.invalidText":"The text contains invisible control characters. Paste it again as plain text.","skill.tooMany":"The maximum number of skills has been reached here.",
      "skill.departmentNotFound":"This department no longer exists. Reload the page.","skill.noDepartment":"This agent is in the lobby: it has no department to promote the skill to.",
      "skill.folderMissing":"the assigned folder no longer exists or cannot be reached","skill.folderLink":".agents or .agents\\skills is a link; for safety it is not followed","skill.folderNotDirectory":".agents or .agents\\skills is a file, not a folder",
      "skill.sourceLimit":"too many skills: only the first 50 by name are read; these were left out",
      "skill.notFound":"That skill no longer exists. The list was reloaded.","skill.agentNotFound":"This agent no longer exists. Reload the page.",
      "skill.targetNotFound":"The destination agent no longer exists.","skill.targetNameTaken":"The destination already has a skill with that name. Rename one of them first.",
      "skill.targetTooMany":"The destination already has the maximum number of skills.","skill.sameAgent":"Choose another agent.","skill.copyTooLarge":"The skill folder has too many files to copy.",
      "skill.missingSkillFile":"no SKILL.md file","skill.missingFrontMatter":"SKILL.md has no front matter (--- name / description ---)","skill.missingName":"SKILL.md has no name",
      "skill.nameMismatch":"the name in SKILL.md is not the folder name","skill.fileTooLarge":"SKILL.md is too large","skill.notUtf8":"SKILL.md is not UTF-8 text","skill.unreadable":"SKILL.md cannot be read",
      "skill.zipInvalid":"The file is not a valid .zip.","skill.zipEncrypted":"The .zip is password-protected; it cannot be imported.","skill.zipTooLarge":"The .zip is too large once decompressed (limit: 100 MB, 20 MB compressed).",
      "skill.zipTooManyEntries":"The .zip has too many entries (limit: 2,000).","skill.zipTooManyFiles":"The .zip has too many files (limit: 500).","skill.zipFileTooLarge":"A file in the .zip is larger than 10 MB",
      "skill.zipSkillTooLarge":"One skill has more than 200 files or 50 MB","skill.zipTooManySkills":"The .zip has more than 30 skills.","skill.zipNoSkill":"The .zip has no SKILL.md, so there is no skill to import.",
      "skill.zipUnsafePath":"Rejected for safety: the .zip has a path that leaves its folder (\"..\" or absolute)","skill.zipInvalidName":"The .zip has a file name Windows does not allow (CON, NUL, COM1, characters like : * ?, or a final dot or space)",
      "skill.zipPathTooLong":"The .zip has a path that is too long or too deep","skill.zipDuplicatePath":"The .zip has two files with the same name (differing only in upper/lower case)","skill.zipLink":"Rejected for safety: the .zip contains a link (symlink) or special file",
      "skill.zipCorrupt":"The .zip is damaged","skill.importExpired":"This preview is no longer valid. Choose the .zip again.","skill.importNothing":"Choose at least one skill to import.",
      "skill.importDuplicate":"Two skills would end up with the same name","skill.importInvalid":"That choice is not valid.","skill.disk":"The skill files could not be read or written."} as Record<string,string>,
    failed:"The change could not be saved. Check that the app is still running and try again.",
    files:(count:number,size:string)=>`${count} ${count===1?"file":"files"} · ${size}`,filesMore:"…and more files not listed",
    resourcesStored:"Resources the agent can read",resourcesHint:"In live mode the agent gets the catalog with the path of each SKILL.md and reads the skill and these files when it needs them (it cannot run scripts). In simulation, or if file tools are unavailable, it receives the SKILL.md content as before.",
    scriptsWarning:"Contains executable scripts. They are never run when importing or using the skill; review them before agents can run files.",
    executable:"executable",
    importZip:"Import skill (.zip)",importTitle:"Import skills from a .zip",reading:"Reading the .zip…",
    importHint:"Review what will be added. Nothing is saved until you confirm, and nothing inside the .zip is run.",
    ignored:(n:number)=>`${n} ${n===1?"file was":"files were"} outside any skill folder or system clutter (__MACOSX, .DS_Store) and will not be imported.`,
    freeSlots:(n:number)=>`Room for ${n} more ${n===1?"skill":"skills"} here.`,
    folderInZip:(f:string)=>`Folder in the .zip: ${f}`,
    conflict:"There is already a skill with this name here.",needsRename:"The name in SKILL.md is not valid: give it a new name.",
    action:"What to do",actions:{import:"Import",rename:"Import with another name",replace:"Replace the current one (it goes to the trash)",skip:"Do not import"} as Record<string,string>,
    newName:"New name",
    confirmImport:(n:number)=>n===1?"Import 1 skill":`Import ${n} skills`,importing:"Importing…",
    imported:(names:string[])=>names.length===1?`Skill “${names[0]}” imported.`:`${names.length} skills imported: ${names.join(", ")}.`,
    zipTooBig:(max:string)=>`The .zip is larger than ${max}.`,
    dropHint:"Drop the .zip here to import its skills",
    dropNotZip:(name:string)=>`“${name}” is not a .zip. Drop a .zip file that contains skill folders (each with a SKILL.md).`,
    dropMany:"Drop a single .zip at a time.",
    dropBusy:"Finish or cancel what you are doing here before importing a .zip."},
  es:{of:"Skills de",ofDepartment:"Skills del departamento:",close:"Cerrar",
    departmentHint:"Las comparten todos los agentes de este departamento. Viven en la carpeta del departamento (.agents\\skills). Cada agente puede desactivarlas en su propio panel de skills, y una skill propia del agente con el mismo nombre gana sobre estas.",
    departmentEmpty:"Este departamento aún no tiene skills propias.",departmentLimit:(max:number)=>`Límite alcanzado: ${max} skills por departamento.`,
    readOnly:"Solo lectura",readOnlyTitle:"Skills de carpetas asignadas: solo lectura. La app nunca modifica tus archivos.",
    readOnlyNotice:"Skills de carpetas asignadas: solo lectura; la app no modifica tus archivos. Vienen de .agents\\skills dentro de cada carpeta asignada al departamento y guían a los agentes: asigna solo carpetas cuyo contenido sea de confianza. Para cambiar una, edita su SKILL.md en esa carpeta.",
    folderSkillsTitle:"De carpetas asignadas",departmentSkillsTitle:"Del departamento",
    editedInDepartment:"Se edita en la configuración del departamento (Configurar).",
    viewContent:"Ver contenido",truncated:"Contenido más largo de lo que admite el editor de la app: solo se muestra el principio y no se puede editar aquí (edita su SKILL.md).",
    promote:"Promover a skill del departamento",promoted:(name:string)=>`«${name}» copiada al departamento: ya la reciben todos sus agentes. Este agente conserva su copia propia, que sigue teniendo prioridad para él (elimínala o desactívala para usar la del departamento).`,
    copyToAgent:"Copiar a agente…",copyToAgentTitle:(name:string)=>`Copiar «${name}» a un agente`,
    confirmDeleteDepartment:(name:string)=>`¿Eliminar la skill del departamento «${name}»? Dejará de llegar a todos sus agentes. Se mueve a la papelera de la app (.sheansukeagents\\trash).`,
    problemsAt:{agent:"Skills propias del agente",department:"Carpeta del departamento",folder:"Carpeta asignada"} as Record<string,string>,
    reload:"Recargar",
    hint:"Conocimiento reutilizable: un nombre, cuándo usarla y su contenido (formato SKILL.md).",
    howTitle:"¿Cómo llegan al agente?",
    delivery:(budget:string)=>`Por ahora el agente recibe la lista y el contenido de SKILL.md de sus skills activas en cada turno, dentro de este límite: ${budget} (los demás archivos de la skill se guardan pero no se envían). Las que no caben van solo con nombre y descripción, o no se envían. Más adelante, cuando los agentes puedan leer archivos, cargarán cada skill solo cuando la necesiten.`,
    used:(used:string,budget:string)=>`${used} de ${budget} caracteres usados por turno`,usedNoLimit:(used:string)=>`${used} caracteres usados por turno (sin lÃ­mite)`,
    noLimit:"sin lÃ­mite",charsUnit:"caracteres",
    planTitle:"QuÃ© recibe este agente en cada turno",planFull:"Se envÃ­an completas",planCatalog:"Solo nombre y descripciÃ³n (el contenido no cupo)",planOmitted:"No se envÃ­an (ni siquiera cupo el nombre)",planNone:"ninguna",
    planWarn:"Toda skill que no se envÃ­a completa aparece arriba: nada se descarta en silencio.",changeLimit:"Cambia el lÃ­mite en Ajustes âº Agentes.",
    loading:"Cargando skills…",empty:"Este agente aún no tiene skills (propias, del departamento ni de sus carpetas).",
    add:"Nueva skill",limitReached:(max:number)=>`Límite alcanzado: ${max} skills por agente.`,
    origin:{agent:"Agente",department:"Departamento",folder:"Carpeta"} as Record<string,string>,
    active:"Activa",off:"Desactivada",shadowed:(by:string)=>`La reemplaza la skill de ${by} con el mismo nombre`,
    full:"Se envía completa",catalogOnly:"Solo nombre y descripción (el contenido no cabe en el presupuesto)",omitted:"No se envía (no cabe en el presupuesto)",
    chars:(v:string)=>`${v} caracteres`,
    enable:"Activar",disable:"Desactivar",switchLabel:(name:string)=>`Skill ${name} activa`,
    edit:"Editar",copyTo:"Copiar a…",remove:"Eliminar",
    confirmDelete:(name:string)=>`¿Eliminar la skill «${name}»? Se mueve a la papelera de la app (.sheansukeagents\\trash).`,cancel:"Cancelar",
    copyTitle:(name:string)=>`Copiar «${name}» a otro agente`,copyTarget:"Agente",copyHint:"La copia es independiente: los cambios posteriores no se sincronizan.",copyButton:"Copiar",noTargets:"No hay otros agentes.",
    lobby:"Lobby",
    newTitle:"Nueva skill",editTitle:(name:string)=>`Editar «${name}»`,
    name:"Nombre",nameHint:"Minúsculas, números y guiones (por ejemplo: revisar-codigo). Hasta 64.",
    description:"Descripción",descriptionHint:"Qué hace y cuándo usarla: el agente decide con este texto.",
    content:"Contenido",contentPlaceholder:"# Pasos\n1. …\n\n# Ejemplos\n…",
    count:(v:number,max:number)=>`${v.toLocaleString("es")} / ${max.toLocaleString("es")}`,
    save:"Guardar skill",saving:"Guardando…",discard:"Descartar",shortcut:"Ctrl+Enter guarda.",unsaved:"Cambios sin guardar",
    confirmClose:"Tienes cambios sin guardar en la skill.",discardClose:"Descartar y cerrar",keepEditing:"Seguir editando",
    created:(name:string)=>`Skill «${name}» creada. Se aplica desde el próximo mensaje o paso.`,saved:(name:string)=>`Skill «${name}» guardada.`,
    deleted:(name:string)=>`Skill «${name}» movida a la papelera.`,copied:(name:string,to:string)=>`«${name}» copiada a ${to}.`,
    switched:(name:string,on:boolean)=>`Skill «${name}» ${on?"activada":"desactivada"}.`,
    problemsTitle:"Carpetas que no se pudieron leer como skills",
    errors:{"skill.invalidName":"Usa solo minúsculas, números y guiones simples, sin guion al principio ni al final.","skill.nameTaken":"Ya hay una skill con ese nombre aquí.",
      "skill.descriptionRequired":"Escribe una descripción.","skill.descriptionTooLong":"La descripción es demasiado larga.","skill.bodyRequired":"Escribe el contenido de la skill.","skill.bodyTooLong":"El contenido es demasiado largo.",
      "skill.invalidText":"El texto tiene caracteres de control invisibles. Pégalo de nuevo como texto sin formato.","skill.tooMany":"Aquí ya se alcanzó el máximo de skills.",
      "skill.departmentNotFound":"Este departamento ya no existe. Recarga la página.","skill.noDepartment":"Este agente está en el lobby: no tiene departamento al que promover la skill.",
      "skill.folderMissing":"la carpeta asignada ya no existe o no está accesible","skill.folderLink":".agents o .agents\\skills es un enlace; por seguridad no se sigue","skill.folderNotDirectory":".agents o .agents\\skills es un archivo, no una carpeta",
      "skill.sourceLimit":"demasiadas skills: solo se leen las 50 primeras por nombre; quedaron fuera estas",
      "skill.notFound":"Esa skill ya no existe. Se recargó la lista.","skill.agentNotFound":"Este agente ya no existe. Recarga la página.",
      "skill.targetNotFound":"El agente de destino ya no existe.","skill.targetNameTaken":"El destino ya tiene una skill con ese nombre. Renombra una de las dos primero.",
      "skill.targetTooMany":"El destino ya tiene el máximo de skills.","skill.sameAgent":"Elige otro agente.","skill.copyTooLarge":"La carpeta de la skill tiene demasiados archivos para copiarla.",
      "skill.missingSkillFile":"no tiene archivo SKILL.md","skill.missingFrontMatter":"SKILL.md no tiene cabecera (--- name / description ---)","skill.missingName":"SKILL.md no tiene nombre",
      "skill.nameMismatch":"el nombre de SKILL.md no coincide con el de la carpeta","skill.fileTooLarge":"SKILL.md es demasiado grande","skill.notUtf8":"SKILL.md no es texto UTF-8","skill.unreadable":"no se puede leer SKILL.md",
      "skill.zipInvalid":"El archivo no es un .zip válido.","skill.zipEncrypted":"El .zip tiene contraseña; no se puede importar.","skill.zipTooLarge":"El .zip es demasiado grande al descomprimirlo (límite: 100 MB, 20 MB comprimido).",
      "skill.zipTooManyEntries":"El .zip tiene demasiadas entradas (límite: 2.000).","skill.zipTooManyFiles":"El .zip tiene demasiados archivos (límite: 500).","skill.zipFileTooLarge":"Un archivo del .zip pesa más de 10 MB",
      "skill.zipSkillTooLarge":"Una skill tiene más de 200 archivos o 50 MB","skill.zipTooManySkills":"El .zip tiene más de 30 skills.","skill.zipNoSkill":"El .zip no tiene ningún SKILL.md, así que no hay skill que importar.",
      "skill.zipUnsafePath":"Rechazado por seguridad: el .zip tiene una ruta que sale de su carpeta (\"..\" o absoluta)","skill.zipInvalidName":"El .zip tiene un nombre de archivo que Windows no permite (CON, NUL, COM1, caracteres como : * ? o punto o espacio final)",
      "skill.zipPathTooLong":"El .zip tiene una ruta demasiado larga o profunda","skill.zipDuplicatePath":"El .zip tiene dos archivos con el mismo nombre (solo cambian mayúsculas/minúsculas)","skill.zipLink":"Rechazado por seguridad: el .zip contiene un enlace (symlink) o archivo especial",
      "skill.zipCorrupt":"El .zip está dañado","skill.importExpired":"Esta vista previa ya no es válida. Elige el .zip de nuevo.","skill.importNothing":"Elige al menos una skill para importar.",
      "skill.importDuplicate":"Dos skills acabarían con el mismo nombre","skill.importInvalid":"Esa elección no es válida.","skill.disk":"No se pudieron leer o escribir los archivos de la skill."} as Record<string,string>,
    failed:"No se pudo guardar el cambio. Comprueba que la app sigue abierta y vuelve a intentarlo.",
    files:(count:number,size:string)=>`${count} ${count===1?"archivo":"archivos"} · ${size}`,filesMore:"…y más archivos no listados",
    resourcesStored:"Recursos que el agente puede leer",resourcesHint:"En modo real el agente recibe el catálogo con la ruta de cada SKILL.md y lee la skill y estos archivos cuando los necesita (no puede ejecutar scripts). En simulación, o si las herramientas de archivos no están disponibles, recibe el contenido de SKILL.md como antes.",
    scriptsWarning:"Contiene scripts ejecutables. Nunca se ejecutan al importar ni al usar la skill; revísalos antes de que los agentes puedan ejecutar archivos.",
    executable:"ejecutable",
    importZip:"Importar skill (.zip)",importTitle:"Importar skills desde un .zip",reading:"Leyendo el .zip…",
    importHint:"Revisa lo que se va a añadir. No se guarda nada hasta que confirmes, y no se ejecuta nada del .zip.",
    ignored:(n:number)=>`${n} ${n===1?"archivo estaba":"archivos estaban"} fuera de cualquier carpeta de skill o eran basura del sistema (__MACOSX, .DS_Store) y no se importarán.`,
    freeSlots:(n:number)=>`Caben ${n} ${n===1?"skill más":"skills más"} aquí.`,
    folderInZip:(f:string)=>`Carpeta en el .zip: ${f}`,
    conflict:"Ya hay una skill con este nombre aquí.",needsRename:"El nombre de SKILL.md no es válido: ponle un nombre nuevo.",
    action:"Qué hacer",actions:{import:"Importar",rename:"Importar con otro nombre",replace:"Reemplazar la actual (va a la papelera)",skip:"No importar"} as Record<string,string>,
    newName:"Nombre nuevo",
    confirmImport:(n:number)=>n===1?"Importar 1 skill":`Importar ${n} skills`,importing:"Importando…",
    imported:(names:string[])=>names.length===1?`Skill «${names[0]}» importada.`:`${names.length} skills importadas: ${names.join(", ")}.`,
    zipTooBig:(max:string)=>`El .zip pesa más de ${max}.`,
    dropHint:"Suelta el .zip aquí para importar sus skills",
    dropNotZip:(name:string)=>`«${name}» no es un .zip. Suelta un archivo .zip con carpetas de skills (cada una con su SKILL.md).`,
    dropMany:"Suelta un solo .zip cada vez.",
    dropBusy:"Termina o cancela lo que haces aquí antes de importar un .zip."},
};
type Copy=typeof copy.en;

type Editing={mode:"new"}|{mode:"edit";name:string};
const blank:SkillInput={name:"",description:"",body:""};

type Owner={kind:"agent";agent:DepartmentAgent}|{kind:"department";department:DepartmentInfo};
type EditorProps={agents:DepartmentAgent[];departments:DepartmentInfo[];language:Language;disabled?:boolean;onClose?:()=>void;variant?:"scene"|"settings"};

/**
 * The agent's skills: its resolved catalog (own, department and assigned folder skills) with origin, state and how
 * each one is sent, plus create, edit, delete, import, switch on/off, copy to another agent and promote to the
 * department. Used in the scene's agent panel (variant "scene", retro look) and in Settings > Agents.
 */
/** Which of the agent's skills go whole, as name and description only, or not at all, as the engine planned them. */
function DeliveryPlan({c,skills}:{c:typeof copy.en;skills:AgentSkill[]}){
  const plan=deliverySummary(skills);
  if(!plan.full.length&&!plan.catalogOnly.length&&!plan.omitted.length)return null;
  const row=(label:string,names:string[],warn:boolean)=><li className={warn&&names.length?"is-warning":undefined}><strong>{warn&&names.length?"â² ":"â "}{label} ({names.length}):</strong> {names.length?names.join(", "):c.planNone}</li>;
  return <div className="agent-skills-plan" role="group" aria-label={c.planTitle}>
    <strong>{c.planTitle}</strong>
    <ul>{row(c.planFull,plan.full,false)}{row(c.planCatalog,plan.catalogOnly,true)}{row(c.planOmitted,plan.omitted,true)}</ul>
    {(plan.catalogOnly.length>0||plan.omitted.length>0)&&<small>{c.planWarn}</small>}
  </div>;
}

export function AgentSkillsEditor({agent,...props}:{agent:DepartmentAgent}&EditorProps){
  return <SkillsEditor owner={{kind:"agent",agent}} {...props}/>;
}
/**
 * The department's skills (.agents\skills of its folder, shared by its agents) with the same tools as an agent's
 * own skills, plus the skills of its assigned folders, read only. Used in the scene's "Configure" panel and in
 * Settings > Agents (department section).
 */
export function DepartmentSkillsEditor({department,...props}:{department:DepartmentInfo}&EditorProps){
  return <SkillsEditor owner={{kind:"department",department}} {...props}/>;
}

/** The engine owns the data; every change returns the fresh list. */
function SkillsEditor({owner,agents,departments,language,disabled=false,onClose,variant="settings"}:{owner:Owner}&EditorProps){
  const c=copy[language];
  const isAgent=owner.kind==="agent";
  const ownerId=owner.kind==="agent"?owner.agent.id:owner.department.id;
  const target:api.SkillOwner={kind:owner.kind,id:ownerId};
  const ownerName=owner.kind==="agent"?owner.agent.name:departmentDisplayName(owner.department,language);
  const agentDepartment=owner.kind==="agent"?owner.agent.departmentId:null;
  const [data,setData]=useState<AgentSkills|null>(null);
  const [loadError,setLoadError]=useState("");
  const [busy,setBusy]=useState(false);
  const [notice,setNotice]=useState("");
  const [actionError,setActionError]=useState("");
  const [editing,setEditing]=useState<Editing|null>(null);
  const [draft,setDraft]=useState<SkillInput>(blank);
  const [original,setOriginal]=useState<SkillInput>(blank);
  const [touched,setTouched]=useState(false);
  const [formError,setFormError]=useState("");
  const [confirmingClose,setConfirmingClose]=useState<null|"panel"|"form">(null);
  const [deleting,setDeleting]=useState<string|null>(null);
  const [copying,setCopying]=useState<string|null>(null);
  const [copyTarget,setCopyTarget]=useState("");
  const [importing,setImporting]=useState<{preview:ImportPreview;choices:ImportChoice[]}|null>(null);
  const [importError,setImportError]=useState("");
  const [reading,setReading]=useState(false);
  const zipInput=useRef<HTMLInputElement>(null);
  const request=useRef(0);
  const root=useRef<HTMLElement>(null);
  const nameInput=useRef<HTMLInputElement>(null);
  const id=`skills-${variant}-${owner.kind}-${ownerId}`;

  const load=useCallback(async()=>{
    const ticket=++request.current;
    setLoadError("");
    try{const fresh=await api.listSkills(target);if(ticket===request.current)setData(fresh)}
    catch(e){if(ticket===request.current)setLoadError(message(e,c))}
  },[owner.kind,ownerId,language]);
  useEffect(()=>{setData(null);setEditing(null);setDeleting(null);setCopying(null);setNotice("");setActionError("");setImporting(null);setImportError("");void load()},[owner.kind,ownerId,agentDepartment]);
  // A skill added from outside (an Apply of a proposal from another tool) shows up in the open list; the form being edited is not touched.
  useDataChanged(()=>{if(!busy)void load()});
  // A preview left open keeps a staging folder; the engine also removes old ones after an hour.
  const pendingToken=useRef<string|null>(null);
  useEffect(()=>{pendingToken.current=importing?.preview.token??null},[importing]);
  useEffect(()=>()=>{if(pendingToken.current)void api.cancelImport(target,pendingToken.current).catch(()=>{})},[owner.kind,ownerId]);
  useEffect(()=>{if(variant==="scene"&&isAgent)root.current?.querySelector<HTMLElement>("button,input")?.focus()},[]);
  useEffect(()=>{if(editing)requestAnimationFrame(()=>nameInput.current?.focus())},[editing]);

  /** Runs a change; the engine answers with the whole fresh list. A stale "not found" reloads the list. */
  async function change(action:()=>Promise<AgentSkills>,done:string,onError?:(text:string)=>void):Promise<boolean>{
    if(busy||disabled)return false;
    setBusy(true);setNotice("");setActionError("");
    const ticket=++request.current;
    try{const fresh=await action();if(ticket===request.current)setData(fresh);setNotice(done);return true}
    catch(e){const text=message(e,c);(onError??setActionError)(text);if(String(e instanceof Error?e.message:e).trim()==="skill.notFound")void load();return false}
    finally{setBusy(false)}
  }

  const own=(data?.skills??[]).filter(skill=>skill.origin.kind===owner.kind);
  const limits={maxDescription:data?.maxDescription??1024,maxBody:data?.maxBody??12000};
  const takenNames=own.map(skill=>skill.name).filter(name=>editing?.mode!=="edit"||name!==editing.name);
  const check:SkillCheck=editing?checkSkill(draft,limits,takenNames):{};
  const valid=!check.name&&!check.description&&!check.body;
  const dirty=!!editing&&(draft.name.trim()!==original.name||cleanDescription(draft.description)!==original.description||cleanBody(draft.body)!==original.body);
  const atLimit=own.length>=(data?.maxSkills??30);
  const folderSkills=(data?.skills??[]).filter(skill=>skill.origin.kind==="folder");
  const hasFolderOrigin=folderSkills.length>0||(data?.problems??[]).some(problem=>problem.origin?.startsWith("folder:"));

  function startNew(){setEditing({mode:"new"});setDraft(blank);setOriginal(blank);setTouched(false);setFormError("");setDeleting(null);setCopying(null);setNotice("")}
  function startEdit(skill:AgentSkill){const values={name:skill.name,description:skill.description,body:skill.body??""};setEditing({mode:"edit",name:skill.name});setDraft(values);setOriginal(values);setTouched(false);setFormError("");setDeleting(null);setCopying(null);setNotice("")}
  function closeForm(){setEditing(null);setConfirmingClose(null);setFormError("")}
  async function save(){
    if(!editing||busy)return;
    setTouched(true);
    if(!valid||!dirty)return;
    const input={name:draft.name.trim(),description:cleanDescription(draft.description),body:cleanBody(draft.body)};
    const ok=editing.mode==="new"
      ?await change(()=>api.createSkill(target,input),c.created(input.name),setFormError)
      :await change(()=>api.updateSkill(target,editing.name,input),c.saved(input.name),setFormError);
    if(ok)closeForm();
  }
  async function pickZip(file:File|undefined){
    if(!file||reading)return;
    setNotice("");setActionError("");setImportError("");
    if(file.size>MAX_ZIP_BYTES){setActionError(c.zipTooBig(formatBytes(MAX_ZIP_BYTES,language)));return}
    setReading(true);
    try{
      const preview=await api.previewImport(target,await file.arrayBuffer());
      setImporting({preview,choices:defaultChoices(preview,own.map(skill=>skill.name))});
    }catch(e){setActionError(message(e,c))}
    finally{setReading(false);if(zipInput.current)zipInput.current.value=""}
  }
  /** Dropping a .zip does the same as choosing it: a preview to review, nothing is saved until the user confirms. */
  function dropFiles(files:File[]){
    setNotice("");setActionError("");
    if(reading||busy)return;
    if(editing||importing||confirmingClose){setActionError(c.dropBusy);return}
    if(atLimit){setActionError(isAgent?c.limitReached(data?.maxSkills??30):c.departmentLimit(data?.maxSkills??30));return}
    const check=checkDroppedZip(files);
    if(check==="none")return;
    if(check==="many"){setActionError(c.dropMany);return}
    if(check==="notZip"){setActionError(c.dropNotZip(files[0].name));return}
    void pickZip(files[0]);
  }
  const drop=useFileDrop({enabled:!!data&&!disabled,onFiles:dropFiles});
  function cancelImport(){if(importing)void api.cancelImport(target,importing.preview.token).catch(()=>{});setImporting(null);setImportError("")}
  function setChoice(index:number,patch:Partial<ImportChoice>){setImporting(current=>current&&{...current,choices:current.choices.map(choice=>choice.index===index?{...choice,...patch}:choice)});setImportError("")}
  async function confirmImport(){
    if(!importing||busy)return;
    setBusy(true);setImportError("");
    try{
      const result=await api.commitImport(target,importing.preview.token,importing.choices.filter(choice=>choice.action!=="skip"));
      setData(result.skills);setImporting(null);setNotice(c.imported(result.imported));
    }catch(e){setImportError(message(e,c))}
    finally{setBusy(false)}
  }
  function requestClose(){
    if(!onClose)return;
    if(dirty&&confirmingClose!=="panel"){setConfirmingClose("panel");return}
    onClose();
  }
  const agentLabel=(other:DepartmentAgent)=>`${other.name} · ${other.departmentId===null?c.lobby:departmentDisplayName(departments.find(d=>d.id===other.departmentId)??{id:other.departmentId,name:"?"},language)}`;
  // Agents of this department first, then the rest.
  const targets=owner.kind==="agent"?agents.filter(other=>other.id!==owner.agent.id)
    :[...agents.filter(other=>other.departmentId===ownerId),...agents.filter(other=>other.departmentId!==ownerId)];
  const shadowLabel=(by:string|null)=>{const kind=originKind(by);return (c.origin[kind]??by??"").toLowerCase()};

  const row=(skill:AgentSkill)=>{
    const key=`${skill.originKey}/${skill.name}`;
    const mine=skill.origin.kind===owner.kind;
    const on=skill.status!=="disabled";
    const folder=skill.origin.kind==="folder"?skill.origin.path:null;
    return <li key={key} className={`agent-skill is-${skill.status}${folder?" is-read-only":""}`}>
      <div className="agent-skill-head">
        <code className="agent-skill-name">{skill.name}</code>
        <span className={`agent-skill-badge origin-${skill.origin.kind}`} title={folder??undefined}>{c.origin[skill.origin.kind]}</span>
        {folder&&<span className="agent-skill-badge is-read-only" title={c.readOnlyTitle}>🔒 {c.readOnly}</span>}
        {isAgent&&<label className="agent-skill-switch">
          <input type="checkbox" role="switch" checked={on} disabled={disabled||busy} aria-label={c.switchLabel(skill.name)}
            onChange={()=>void change(()=>api.switchSkill(ownerId,skill.originKey,skill.name,!on),c.switched(skill.name,!on))}/>
          <span aria-hidden="true">{on?c.active:c.off}</span>
        </label>}
      </div>
      {folder&&<small className="agent-skill-path"><code title={folder}>{folder}</code></small>}
      <p className="agent-skill-description">{skill.description}</p>
      <small className="agent-skill-state">
        {skill.status==="shadowed"&&<span>⤷ {c.shadowed(shadowLabel(skill.shadowedBy))}</span>}
        {isAgent&&skill.status==="active"&&skill.delivery==="full"&&<span>● {c.full}</span>}
        {isAgent&&skill.status==="active"&&skill.delivery==="catalogOnly"&&<span className="is-warning">▲ {c.catalogOnly}</span>}
        {isAgent&&skill.status==="active"&&skill.delivery==="omitted"&&<span className="is-warning">▲ {c.omitted}</span>}
        <span>{c.chars(n(skill.chars,language))}</span>
      </small>
      <SkillFilesView files={skill.files} c={c} language={language}/>
      {(!mine||skill.bodyTruncated)&&skill.body!==undefined&&<details className="agent-skill-content">
        <summary>{c.viewContent}</summary>
        {skill.bodyTruncated&&<small className="is-warning">▲ {c.truncated}</small>}
        <pre>{skill.body}{skill.bodyTruncated?"\n…":""}</pre>
      </details>}
      {!mine&&skill.origin.kind==="department"&&isAgent&&<small className="agent-instructions-hint">{c.editedInDepartment}</small>}
      {mine&&deleting!==skill.name&&copying!==skill.name&&<div className="agent-skill-actions">
        <button type="button" className="alt compact" disabled={disabled||busy||!!skill.bodyTruncated} title={skill.bodyTruncated?c.truncated:undefined} onClick={()=>startEdit(skill)}>{c.edit}</button>
        <button type="button" className="alt compact" disabled={disabled||busy} onClick={()=>{setCopying(skill.name);setDeleting(null);setCopyTarget(targets[0]?.id??"");setNotice("")}}>{isAgent?c.copyTo:c.copyToAgent}</button>
        {isAgent&&agentDepartment&&<button type="button" className="alt compact" disabled={disabled||busy} onClick={()=>void change(()=>api.promoteSkill(ownerId,skill.name),c.promoted(skill.name))}>⇧ {c.promote}</button>}
        <button type="button" className="alt compact" disabled={disabled||busy} onClick={()=>{setDeleting(skill.name);setCopying(null);setNotice("")}}>{c.remove}</button>
      </div>}
      {deleting===skill.name&&<div className="agent-instructions-confirm" role="alert">
        <span>{isAgent?c.confirmDelete(skill.name):c.confirmDeleteDepartment(skill.name)}</span>
        <span className="inline-actions">
          <button type="button" className="compact danger" autoFocus disabled={busy} onClick={()=>void change(()=>api.deleteSkill(target,skill.name),c.deleted(skill.name)).then(()=>setDeleting(null))}>{c.remove}</button>
          <button type="button" className="alt compact" onClick={()=>setDeleting(null)}>{c.cancel}</button>
        </span>
      </div>}
      {copying===skill.name&&<div className="agent-skill-copy" role="group" aria-label={isAgent?c.copyTitle(skill.name):c.copyToAgentTitle(skill.name)}>
        <strong>{isAgent?c.copyTitle(skill.name):c.copyToAgentTitle(skill.name)}</strong>
        {targets.length===0?<small>{c.noTargets}</small>:<>
          <label htmlFor={`${id}-copy-${skill.name}`}>{c.copyTarget}</label>
          <select id={`${id}-copy-${skill.name}`} autoFocus value={copyTarget} onChange={e=>setCopyTarget(e.target.value)}>
            {targets.map(other=><option key={other.id} value={other.id}>{agentLabel(other)}</option>)}
          </select>
          <small>{c.copyHint}</small>
        </>}
        <span className="inline-actions">
          {targets.length>0&&<button type="button" className="compact" disabled={busy||!copyTarget} onClick={()=>{const to=targets.find(other=>other.id===copyTarget);if(to)void change(()=>api.copySkill(target,skill.name,to.id),c.copied(skill.name,to.name)).then(ok=>{if(ok)setCopying(null)})}}>{c.copyButton}</button>}
          <button type="button" className="alt compact" onClick={()=>setCopying(null)}>{c.cancel}</button>
        </span>
      </div>}
    </li>;
  };

  return <section ref={root} className={`agent-instructions agent-skills is-${variant} is-owner-${owner.kind}${drop.over?" is-drop-target":""}`} aria-labelledby={`${id}-title`} aria-busy={busy} {...drop.props}
    onKeyDown={e=>{if(e.key!=="Escape")return;
      // In the department panel an idle Escape belongs to the surrounding panel (it closes it).
      if(!isAgent&&!confirmingClose&&!importing&&!deleting&&!copying&&!editing&&!onClose)return;
      e.preventDefault();e.stopPropagation();
      if(confirmingClose){setConfirmingClose(null);return}
      if(importing){cancelImport();return}
      if(deleting||copying){setDeleting(null);setCopying(null);return}
      if(editing){if(dirty){setConfirmingClose("form");return}closeForm();return}
      requestClose()}}>
    <div className={"agent-instructions-header"+(onClose?" panel-head":"")}>
      <strong id={`${id}-title`}>{isAgent?c.of:c.ofDepartment} {ownerName}</strong>
      {!isAgent&&<button type="button" className="alt compact agent-skills-reload" disabled={busy} onClick={()=>void load()} title={c.reload} aria-label={c.reload}>↻</button>}
      {onClose&&<button type="button" className="agent-instructions-close" aria-label={c.close} onClick={requestClose}>×</button>}
    </div>
    {drop.over&&<p className="drop-banner" role="status">⇪ {c.dropHint}</p>}
    <p className="agent-instructions-hint">{isAgent?c.hint:c.departmentHint}</p>
    {isAgent&&<details className="agent-skills-how"><summary>{c.howTitle}</summary><p className="agent-instructions-hint">{c.delivery(data?.budget===null?c.noLimit:`${n(data?.budget??16000,language)} ${c.charsUnit}`)}</p></details>}
    {isAgent&&data&&<div className="agent-skills-budget">
      {data.budget===null
        ?<span id={`${id}-budget`}>{c.usedNoLimit(n(data.used,language))}</span>
        :<><label htmlFor={`${id}-budget`}>{c.used(n(data.used,language),n(data.budget,language))}</label>
          <meter id={`${id}-budget`} min={0} max={data.budget} value={data.used} high={data.budget*.85} optimum={0}/></>}
      <DeliveryPlan c={c} skills={data.skills}/>
      <small>{c.changeLimit}</small>
    </div>}
    {confirmingClose==="panel"&&<div className="agent-instructions-confirm" role="alert">
      <span>{c.confirmClose}</span>
      <span className="inline-actions"><button type="button" className="compact danger" onClick={()=>onClose?.()}>{c.discardClose}</button><button type="button" className="alt compact" onClick={()=>setConfirmingClose(null)}>{c.keepEditing}</button></span>
    </div>}
    {loadError&&<p className="error" role="alert">{loadError} <button type="button" className="alt compact" onClick={()=>void load()}>↻</button></p>}
    {!data&&!loadError&&<p className="agent-skills-loading" role="status">{c.loading}</p>}
    {notice&&<small className="agent-instructions-saved" role="status">✓ {notice}</small>}
    {actionError&&<small className="error" role="alert">{actionError}</small>}

    {data&&!editing&&!importing&&<div className="agent-skills-toolbar">
      <button type="button" className="compact" disabled={disabled||busy||atLimit} onClick={startNew}>+ {c.add}</button>
      <button type="button" className="alt compact" disabled={disabled||busy||reading||atLimit} onClick={()=>zipInput.current?.click()}>{reading?c.reading:`⇪ ${c.importZip}`}</button>
      <input ref={zipInput} type="file" accept=".zip,application/zip,application/x-zip-compressed" hidden tabIndex={-1} aria-hidden="true" onChange={e=>void pickZip(e.target.files?.[0])}/>
      {atLimit&&<small>{isAgent?c.limitReached(data.maxSkills):c.departmentLimit(data.maxSkills)}</small>}
    </div>}
    {importing&&<ImportPanel id={id} c={c} language={language} preview={importing.preview} choices={importing.choices} ownNames={own.map(skill=>skill.name)} busy={busy} disabled={disabled}
      error={importError} onChoice={setChoice} onConfirm={()=>void confirmImport()} onCancel={cancelImport}/>}

    {editing&&<form className="agent-skills-form" aria-labelledby={`${id}-form-title`} noValidate onSubmit={e=>{e.preventDefault();void save()}}
      onKeyDown={e=>{if(e.key==="Enter"&&(e.ctrlKey||e.metaKey)){e.preventDefault();void save()}}}>
      <strong id={`${id}-form-title`}>{editing.mode==="new"?c.newTitle:c.editTitle(editing.name)}</strong>
      <label htmlFor={`${id}-name`}>{c.name}</label>
      <input ref={nameInput} id={`${id}-name`} value={draft.name} maxLength={64} autoComplete="off" spellCheck={false} disabled={busy}
        aria-invalid={touched&&!!check.name} aria-describedby={`${id}-name-hint`}
        onChange={e=>{setDraft({...draft,name:e.target.value});setFormError("")}}
        onBlur={()=>{if(draft.name&&!draft.name.match(/^[a-z0-9-]*$/))setDraft(d=>({...d,name:suggestSkillName(d.name)}))}}/>
      <small id={`${id}-name-hint`} className={touched&&check.name?"error":undefined}>{touched&&check.name?c.errors[`skill.${check.name}`]:c.nameHint}</small>
      <label htmlFor={`${id}-description`}>{c.description}</label>
      <textarea id={`${id}-description`} className="agent-skills-description" rows={2} value={draft.description} disabled={busy}
        aria-invalid={touched&&!!check.description} aria-describedby={`${id}-description-hint ${id}-description-count`}
        onChange={e=>{setDraft({...draft,description:e.target.value});setFormError("")}}/>
      <span className="agent-instructions-meta">
        <small id={`${id}-description-hint`} className={touched&&check.description?"error":undefined}>{touched&&check.description?c.errors[`skill.${check.description}`]:c.descriptionHint}</small>
        <small id={`${id}-description-count`} className={"agent-instructions-count"+(check.description==="descriptionTooLong"?" error":"")}>{c.count(countChars(cleanDescription(draft.description)),limits.maxDescription)}</small>
      </span>
      <label htmlFor={`${id}-body`}>{c.content}</label>
      <textarea id={`${id}-body`} className="agent-skills-body" rows={variant==="scene"?9:10} value={draft.body} placeholder={c.contentPlaceholder} spellCheck disabled={busy}
        aria-invalid={touched&&!!check.body} aria-describedby={`${id}-body-count${touched&&check.body?` ${id}-body-error`:""}`}
        onChange={e=>{setDraft({...draft,body:e.target.value});setFormError("")}}/>
      <span className="agent-instructions-meta">
        {touched&&check.body?<small id={`${id}-body-error`} className="error">{c.errors[`skill.${check.body}`]}</small>:<span/>}
        <small id={`${id}-body-count`} className={"agent-instructions-count"+(check.body==="bodyTooLong"?" error":"")} aria-live="polite">{c.count(countChars(cleanBody(draft.body)),limits.maxBody)}</small>
      </span>
      {dirty&&<small className="agent-instructions-dirty">● {c.unsaved}</small>}
      {formError&&<small className="error" role="alert">{formError}</small>}
      {confirmingClose==="form"?<div className="agent-instructions-confirm" role="alert">
        <span>{c.confirmClose}</span>
        <span className="inline-actions"><button type="button" className="compact danger" onClick={closeForm}>{c.discardClose}</button><button type="button" className="alt compact" onClick={()=>setConfirmingClose(null)}>{c.keepEditing}</button></span>
      </div>:<div className="agent-instructions-actions">
        <button type="submit" className="compact" disabled={disabled||busy||!dirty}>{busy?c.saving:c.save}</button>
        <button type="button" className="alt compact" disabled={busy} onClick={()=>{if(dirty){setConfirmingClose("form");return}closeForm()}}>{dirty?c.discard:c.cancel}</button>
        <small className="agent-instructions-shortcut">{c.shortcut}</small>
      </div>}
    </form>}

    {data&&!editing&&!importing&&(isAgent
      ?<>
        {hasFolderOrigin&&<p className="agent-skills-readonly" role="note">🔒 {c.readOnlyNotice}</p>}
        {data.skills.length===0?<p className="agent-instructions-empty agent-skills-empty">{c.empty}</p>:<ul className="agent-skills-list">{data.skills.map(row)}</ul>}
      </>
      :<>
        {own.length===0?<p className="agent-instructions-empty agent-skills-empty">{c.departmentEmpty}</p>:<ul className="agent-skills-list">{own.map(row)}</ul>}
        {hasFolderOrigin&&<>
          <strong className="agent-skills-group">{c.folderSkillsTitle}</strong>
          <p className="agent-skills-readonly" role="note">🔒 {c.readOnlyNotice}</p>
          {folderSkills.length>0&&<ul className="agent-skills-list">{folderSkills.map(row)}</ul>}
        </>}
      </>)}
    {data&&data.problems.length>0&&<div className="agent-skills-problems" role="note">
      <strong>{c.problemsTitle}</strong>
      {problemsByOrigin(data.problems).map(([origin,problems])=>{
        const kind=originKind(origin);
        const path=kind==="folder"?data.skills.find(skill=>skill.originKey===origin&&skill.origin.kind==="folder")?.origin:undefined;
        return <div key={origin} className="agent-skills-problem-group">
          <small>{c.problemsAt[kind]??origin}{path&&path.kind==="folder"?`: ${path.path}`:""}</small>
          <ul>{problems.map(problem=><li key={problem.folder+problem.code}><code>{problem.folder}</code>: {c.errors[problem.code]??problem.code}</li>)}</ul>
        </div>})}
    </div>}
  </section>;
}

/** Engine errors are "skill.<code>" or "skill.<code>|<path or name>"; the detail is shown after the translated text. */
function message(e:unknown,c:Copy){
  const raw=(e instanceof Error?e.message:String(e)).trim();
  const cut=raw.indexOf("|");
  const [code,detail]=cut<0?[raw,""]:[raw.slice(0,cut),raw.slice(cut+1)];
  const text=c.errors[code];
  if(!text)return c.failed;
  return detail?`${text.replace(/[.:]$/,"")}: ${detail}`:text;
}

/** The files of a skill folder (read-only) and what the agent can do with them today. */
function SkillFilesView({files,c,language}:{files:SkillFiles|undefined;c:Copy;language:Language}){
  if(!files||files.list.length===0)return null;
  const extra=resources(files);
  const total=files.list.reduce((sum,file)=>sum+file.bytes,0);
  const scripts=hasExecutables(files);
  return <div className="agent-skill-files">
    {(extra.length>0||scripts)&&<p className="agent-skill-flags">
      {extra.length>0&&<span className="agent-skill-tag is-stored" title={c.resourcesHint}>▣ {c.resourcesStored}</span>}
      {scripts&&<span className="agent-skill-tag is-scripts" role="note">⚠ {c.scriptsWarning}</span>}
    </p>}
    <details>
      <summary>{c.files(files.list.length+(files.truncated?1:0),formatBytes(total,language))}</summary>
      {extra.length>0&&<small className="agent-skill-files-hint">{c.resourcesHint}</small>}
      <ul>{files.list.map(file=><li key={file.path}><code>{file.path}</code>{file.executable&&<span className="agent-skill-exec"> · {c.executable}</span>}<small>{formatBytes(file.bytes,language)}</small></li>)}
        {files.truncated&&<li><small>{c.filesMore}</small></li>}</ul>
    </details>
  </div>;
}

/** Preview of a .zip import: every skill found, its files and warnings, and what to do with it. */
function ImportPanel({id,c,language,preview,choices,ownNames,busy,disabled,error,onChoice,onConfirm,onCancel}:{id:string;c:Copy;language:Language;preview:ImportPreview;choices:ImportChoice[];ownNames:string[];
  busy:boolean;disabled:boolean;error:string;onChoice:(index:number,patch:Partial<ImportChoice>)=>void;onConfirm:()=>void;onCancel:()=>void}){
  const problems=choiceProblems(preview,choices,ownNames);
  const chosen=choices.filter(choice=>choice.action!=="skip");
  const replacing=chosen.filter(choice=>choice.action==="replace"&&ownNames.includes(preview.skills.find(s=>s.index===choice.index)?.name??"")).length;
  const overLimit=chosen.length-replacing>preview.freeSlots;
  const ready=chosen.length>0&&Object.keys(problems).length===0&&!overLimit;
  return <div className="agent-skills-import" role="group" aria-labelledby={`${id}-import-title`}>
    <strong id={`${id}-import-title`}>{c.importTitle}</strong>
    <small className="agent-instructions-hint">{c.importHint}</small>
    <ul className="agent-skills-list">
      {preview.skills.map(skill=>{
        const choice=choices.find(item=>item.index===skill.index)??{index:skill.index,action:"skip" as const};
        const problem=problems[skill.index];
        const options=skill.problem?["skip"]:skill.needsRename?["rename","skip"]:skill.conflict?["rename","replace","skip"]:["import","rename","skip"];
        return <li key={skill.index} className={"agent-skill"+(skill.problem?" is-disabled":"")}>
          <div className="agent-skill-head"><code className="agent-skill-name">{skill.name||skill.folder||"SKILL.md"}</code>
            {skill.conflict&&<span className="agent-skill-badge is-warning">{c.conflict}</span>}</div>
          {skill.description&&<p className="agent-skill-description">{skill.description}</p>}
          <small className="agent-skill-state">{skill.folder&&<span>{c.folderInZip(skill.folder)}</span>}{!skill.problem&&<span>{c.chars(n(skill.chars,language))}</span>}</small>
          {skill.problem&&<small className="error" role="alert">{message(skill.problem,c)}</small>}
          {skill.needsRename&&<small className="is-warning">▲ {c.needsRename}</small>}
          <SkillFilesView files={skill.files} c={c} language={language}/>
          {!skill.problem&&<div className="agent-skill-import-choice">
            <label htmlFor={`${id}-import-${skill.index}`}>{c.action}</label>
            <select id={`${id}-import-${skill.index}`} value={choice.action} disabled={busy} onChange={e=>onChoice(skill.index,{action:e.target.value as ImportChoice["action"]})}>
              {options.map(action=><option key={action} value={action}>{c.actions[action]}</option>)}
            </select>
            {choice.action==="rename"&&<><label htmlFor={`${id}-import-name-${skill.index}`}>{c.newName}</label>
              <input id={`${id}-import-name-${skill.index}`} value={choice.name??""} maxLength={64} spellCheck={false} autoComplete="off" disabled={busy} aria-invalid={!!problem}
                onChange={e=>onChoice(skill.index,{name:e.target.value})} onBlur={e=>{if(e.target.value&&!/^[a-z0-9-]*$/.test(e.target.value))onChoice(skill.index,{name:suggestSkillName(e.target.value)})}}/></>}
            {problem&&<small className="error">{problem==="invalidName"?c.errors["skill.invalidName"]:problem==="nameTaken"?c.errors["skill.nameTaken"]:c.errors["skill.importDuplicate"]+"."}</small>}
          </div>}
        </li>})}
    </ul>
    {preview.ignored>0&&<small className="agent-instructions-hint">{c.ignored(preview.ignored)}</small>}
    <small className={overLimit?"error":"agent-instructions-hint"}>{overLimit?c.errors["skill.tooMany"]:c.freeSlots(preview.freeSlots)}</small>
    {error&&<small className="error" role="alert">{error}</small>}
    <div className="agent-instructions-actions">
      <button type="button" className="compact" disabled={disabled||busy||!ready} onClick={onConfirm}>{busy?c.importing:c.confirmImport(chosen.length)}</button>
      <button type="button" className="alt compact" disabled={busy} onClick={onCancel}>{c.cancel}</button>
    </div>
  </div>;
}
