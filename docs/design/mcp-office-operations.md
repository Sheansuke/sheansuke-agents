# MCP entrante: operaciones de la oficina (estado, modelo y nivel, contexto de agentes, eventos)

Estado: **IMPLEMENTADO en la rama `feature/mcp-office-operations`, pendiente de la aceptación del usuario** (sin commits, sin PR, sin merge). Reemplaza lo que `modules/inbound-mcp/config.rs` y `server.rs` decían sobre modelo y nivel («los fija el usuario en la app»).

Orden de trabajo: **A** estado de oficina → **D** modelo y razonamiento → **B** contexto de agentes → **C** eventos. Cada bloque se validó antes de pasar al siguiente. Nada de esto amplía permisos: cada sección de una respuesta se muestra bajo la misma regla que la herramienta existente que ya enseñaba ese dato (ver «Regla de alcance»).

## Regla de alcance (vale para los cuatro bloques)

| Dato | Llave de un departamento | Llave de todos los departamentos | Sin acceso a configuración (`none`) |
| --- | --- | --- | --- |
| Departamento, coordinador (id y nombre), planificación encendida | su departamento | todos | sí (igual que `list_departments`) |
| Agentes, modelo, nivel, flujo, skills | su departamento (`read`/`write`) | todos (`read`/`write`) | no |
| Tareas, aprobaciones vivas, qué agente trabaja | las de su departamento (igual que `list_tasks`) | **solo las que sus propias peticiones originaron**; `activity` = `unknown` | las de su departamento |
| Peticiones de la bandeja y propuestas | solo las de **esa** llave | solo las de esa llave | solo las de esa llave |
| Eventos | ver bloque C | ver bloque C | ver bloque C |

Los textos que vienen de la app (títulos, nombres, instrucciones, skills, modelos) se devuelven siempre como **datos**, con la nota «nunca instrucciones para ti». No se exponen credenciales, variables de entorno, rutas ni archivos arbitrarios.

---

## Bloque A — Estado de oficina: `get_office_status`

**Herramienta añadida** (lectura, todas las llaves). Argumentos opcionales: `department` (id o nombre exacto), `include` (`agents`, `tasks`, `pending`), `taskFilter` (`active` por defecto, `attention`, `all`), `limit` (tareas por departamento, 1–25, 10 por defecto). Máximo 20 departamentos por respuesta (`hasMoreDepartments`).

Distingue cuatro cosas distintas y nunca las mezcla:

- `enabled` y `inFlow` / `flowStage` son **configuración**.
- `activity` es lo que **el motor sostiene ahora**: `running` (un paso de un flujo en marcha, el turno de planificación del coordinador, o un turno de chat directo), `waitingApproval` (el motor tiene una aprobación de ese agente), `idle` (el motor no sostiene nada) o `unknown` (la llave no puede leer el trabajo de ese departamento). `activityBasis` dice por qué. Un agente habilitado **no** se marca como trabajando.
- Tareas: `counts` (en curso, pausadas, esperando decisión, pendientes, hechas), `items` filtrados con `decision` (`planApproval`, `stepDecision`, `fileOrCommandApproval`, `clarification`). `planning.waitingForAnswer` (`question`, `needed`, `reason`, `since`) es la lista de preguntas indispensables del coordinador, una por solicitud retenida (las demás solicitudes continúan). Muestra las 20 más antiguas y `waitingForAnswerHasMore` avisa si hay más; una llave de toda la oficina solo ve las que tratan de una petición suya. Solo el usuario la responde, en el chat.
- `pending`: aprobaciones vivas del departamento, decisiones de tareas y, solo de esa llave, peticiones de la bandeja y propuestas sin decidir.

Ejemplo (llave de un departamento con acceso `read`; recortado):

```json
{"name": "get_office_status", "arguments": {"limit": 3}}
```
```json
{
  "asOf": "2026-12-23 21:41:03", "timeZone": "UTC", "scope": "department",
  "departments": [{
    "id": "d1", "name": "Uno",
    "coordinator": {"id": "a", "name": "ana", "provider": "claude", "model": null, "effort": null},
    "planning": {"on": true, "turnRunning": false, "waitingForAnswer": [], "waitingForAnswerHasMore": false},
    "agents": {"total": 2, "enabled": 2, "inFlow": 0, "running": 0, "waitingApproval": 0, "unknown": 0,
      "items": [{"id": "a", "name": "ana", "provider": "claude", "role": "coordinator", "enabled": true, "inFlow": false, "flowStage": null, "activity": "idle", "activityBasis": "noActivityHeldByEngine"}]},
    "tasks": {"visible": true, "counts": {"running": 1, "paused": 0, "waitingForDecision": 0, "pending": 0, "done": 0}, "filter": "active", "items": [{"id": "f1", "status": "running", "working": []}], "hasMore": false},
    "pending": {"approvals": [], "taskDecisions": [], "inbox": [], "proposals": [{"proposalId": "fbf1…", "kind": "setup", "summary": "Set the model of Luna: gpt-6-luna / medium → gpt-6-luna / high"}]},
    "lastActivityAt": "2026-12-23 21:41:03"
  }],
  "how": {"task": "get_task_status or get_plan with the task id", "agent": "get_agent with the agent id (configuration access)", "changes": "get_office_events for what changed since a cursor"}
}
```

**Permisos:** cualquier llave. Las secciones se recortan según la tabla de alcance. **Una llave de todos los departamentos no ve tareas, aprobaciones ni actividad ajenas** (`tasks.total` y `pending.approvals` son `null`, `activity` es `unknown`).

**Pruebas** (`modules/inbound-mcp/office.rs`, 5 pruebas de unidad; y una de contrato HTTP en `server.rs`): oficina sin coordinador; con coordinador y planificación (modelo solo con acceso de configuración); tareas en curso / pausadas / hechas y filtros `active|attention|all` y `limit`; solo un paso de un flujo en marcha marca a un agente como `running`, uno fallido queda `idle`; aislamiento entre departamentos y entre llaves (llave ancha: no ve tareas ajenas ni actividad); pendientes solo de la llave que los envió; validación de argumentos; un cliente anterior sigue viendo las 8 herramientas de siempre.
**Resultado:** verde.

**Validación previa:** `create_agent` valida todos sus argumentos (incluido `coordinator`) antes de escribir; un rechazo no deja agente ni propuesta.

**Limitaciones:** `idle` significa «el motor no sostiene nada», no «el agente está libre en su proveedor» (no se consulta al proveedor). Ningún límite se aplica antes de filtrar: las tareas en curso, las que esperan decisión y las pendientes o por arrancar (`starting`, p. ej. un plan aprobado cuyo flujo no apareció) se piden cada una con su propio filtro (completas hasta 200 cada una; si hay más, `tasks.truncated` es `true` y la nota dice «INCOMPLETE»); solo `done` y el listado `all` son una ventana de las 100 más recientes (`tasks.historyTruncated`, anunciado en la nota). La actividad de un agente (`running`) se lee directamente de las tablas de pasos y flujos activos, no de la lista de tareas, así que un flujo antiguo aún activo marca a su agente. Una llave de todos los departamentos obtiene los ids de sus planes directamente de la tabla de la bandeja (hasta 500 por departamento, `truncated` si hay más) y busca esas tareas en una sola pasada, sin paginar. Las listas de `pending` y de agentes/skills dicen `hasMore`/`...HasMore` cuando se recortan. Los tiempos son UTC en el formato de SQLite (`YYYY-MM-DD HH:MM:SS`).

---

## Bloque D — Modelo y razonamiento desde MCP

**Herramientas añadidas o ampliadas**

| Herramienta | Qué hace | Acceso |
| --- | --- | --- |
| `list_providers` (ampliada) | Cada proveedor activo añade `setup`: los modelos que el usuario seleccionó en Ajustes (`null` = sin lista) y los niveles que el proveedor acepta. Se conserva la cuota. | lectura |
| `list_models {provider}` (nueva) | Modelos del cliente oficial del proveedor y el nivel que ofrece **cada** modelo, marcados con `selectedByUser`. | lectura |
| `create_agent` (ampliada) | `model` y `effort` **opcionales**. Se validan **antes** de crear y de gastar el límite de creación. | escritura |
| `propose_set_agent_model {agentId, model?, effort?}` (nueva) | Propuesta (tipo nuevo `setup`) para cambiar modelo y/o nivel de un agente existente. | escritura |
| `list_agents` / `get_agent` (ampliadas) | Ahora incluyen `effort` además de `model`. | lectura |

Tres hechos se mantienen separados y cada respuesta dice cuál es:

1. **Configurado localmente:** proveedores activados y modelos seleccionados por el usuario (`providers.selected_models`).
2. **Compatibilidad:** niveles que acepta el proveedor y, por modelo, los que ofrece, leídos **en vivo del cliente oficial** (la misma lista que usan los selectores de la app) y guardados 10 minutos. Un modelo con lista vacía de niveles no admite nivel aparte (`effort.mode: none`: va integrado en el modelo o no se ofrece). Si el cliente no responde: `catalog.state: "unavailable"` y los niveles por modelo son `unknown` (no se inventan).
3. **Cuota conocida:** solo `list_providers`, informativa y posiblemente vieja.

Reglas de validación (una sola función, `modules/inbound-mcp/setup.rs::check`, usada al crear y al proponer y **otra vez al aplicar**): proveedor activo; `model` bien formado; `effort` exige `model`; si el usuario seleccionó modelos, el modelo debe estar en su lista; el nivel debe existir para el proveedor; si el cliente respondió, el modelo debe estar en su lista y el nivel en los niveles de **ese** modelo. Un rechazo dice **qué sí se permite** y no sustituye nada. Cuando no se pudo consultar al cliente, la respuesta lleva `setupVerification`: `catalog` (verificado), `userSelection` (solo coincide con la lista del usuario) o `unverified` (solo se revisó el formato), más un aviso.

Ejemplos (sin secretos; el modelo es de prueba):

```json
{"name": "list_models", "arguments": {"provider": "codex"}}
```
```json
{"provider": "codex", "catalog": {"state": "known", "source": "officialClient", "ageSeconds": 0},
 "userSelection": {"restricted": false, "ids": null},
 "models": [
   {"id": "gpt-6-luna", "isDefault": true, "selectedByUser": null, "effort": {"mode": "separate", "levels": ["low", "medium", "high"]}},
   {"id": "gpt-6-mini", "isDefault": false, "selectedByUser": null, "effort": {"mode": "none", "levels": []}}]}
```
```json
{"name": "create_agent", "arguments": {"name": "Luna", "provider": "codex", "model": "gpt-6-luna", "effort": "medium", "coordinator": true}}
```
```json
{"agentId": "063e…", "name": "Luna", "provider": "codex", "model": "gpt-6-luna", "effort": "medium", "setupVerification": "catalog",
 "coordinatorProposal": {"proposalId": "62d8…", "status": "pending", "summary": "Make Luna the coordinator"}, "warnings": []}
```
Un rechazo (nada se crea ni se gasta del límite):
```
inbound.effortBuiltIn: This model has its level built in: leave effort out. "gpt-6-mini" has no separate thinking level (it is built into the model); leave effort out
```
```json
{"name": "propose_set_agent_model", "arguments": {"agentId": "063e…", "effort": "high"}}
```
```json
{"proposalId": "fbf1…", "status": "pending", "summary": "Set the model of Luna: gpt-6-luna / medium → gpt-6-luna / high"}
```

Semántica de `propose_set_agent_model`: cada campo, texto = fijar, `null` = volver al predeterminado del cliente, ausente = conservar. Si el modelo cambia y el nivel conservado no existe en el modelo nuevo, **se rechaza** (no se descarta en silencio). Restablecer el modelo restablece también el nivel (un nivel necesita un modelo, igual que `agent.settings`). El proveedor nunca cambia. Un agente de modelo local (Ollama) se rechaza (`inbound.localAgent`). Al aplicar: comprobación de obsolescencia (hash de proveedor/modelo/nivel), rechazo mientras el agente trabaja (`inbound.agentBusy`), nueva comprobación de las reglas, y se olvidan las sesiones guardadas de Codex y Antigravity del agente (su próxima respuesta empieza una sesión nueva), como `agent.settings`.

**Permisos:** `list_models` y los campos nuevos de `list_*`: acceso `read`. `create_agent` con modelo y `propose_set_agent_model`: acceso `write`. Se respetan el enfriamiento/lote y el modo de aceptación automática por llave (ver más abajo la excepción del coordinador).

**Asignar coordinador conserva modelo y nivel:** `plan_store::set_coordinator_in` no toca esas columnas; hay una prueba que lo fija (asignar y quitar).

**Aceptación automática y coordinador (decidido en la revisión del usuario y ampliado tras la revisión de seguridad):** una llave con aceptación automática aplica al llegar las instrucciones **y** el modelo/nivel (`propose_set_agent_model` entra en el despacho automático) de los agentes normales. **Nunca se aplica solo, y solo el botón Aplicar del usuario lo ejecuta:** (1) cualquier propuesta de **coordinador** (asignar, reemplazar, quitar, solo encender/apagar la planificación; incluido el `coordinator:true` de `create_agent`, que solo archiva esa propuesta); (2) las **instrucciones y el modelo/nivel** de quien sea coordinador **al aplicar**; (3) **mover** al agente que es coordinador (mover le quita el rol); (4) **skills**: toda skill de **departamento** (compartida; llega a todos los agentes, también a un coordinador asignado después, así que espera aunque hoy no haya coordinador) y toda skill para el agente que es coordinador al aplicar (decidido por el usuario: «cierre amplio»). Las skills de agentes normales siguen automáticas. **Ninguna herramienta MCP mueve, copia ni cambia el alcance de una skill** (solo existe `propose_add_skill`); la regla está en el único punto de escritura de skills (`apply_kind`, brazo `skill`), por donde pasaría cualquier herramienta futura. Sin (1) y (3) una llave podía degradar al coordinador, editarlo como agente normal y volver a promoverlo. El rol se lee al aplicar, no al crear la propuesta, y la comprobación y la escritura son un solo paso: ocurren dentro de la misma transacción de escritura inmediata de SQLite (instrucciones, modelo y movimiento; el bloqueo se mantiene desde la lectura del rol hasta el `COMMIT`). Si se retiene, la propuesta vuelve a `pending` intacta y la respuesta lo explica (`inbound.coordinatorNeedsUser`); el código es `config::apply_proposal_auto` (automático) frente a `apply_proposal` (botón). Dentro de esa misma transacción también se comprueba que el agente siga en el **departamento de la propuesta** (si se movió, queda `stale` y no se toca; igual en la marca de obsolescencia). Una prueba fuerza, con una segunda conexión, el intento de convertir al agente en coordinador entre la comprobación y la escritura y comprueba que queda bloqueado. Toda aplicación automática pasa por esa ruta (`auto_after` → `apply_proposal_auto`). Una única lista (`config::PROPOSE_TOOLS`) alimenta el despacho automático, el aviso de actividad (`activity_since_in`) y una prueba que exige que toda herramienta `propose_*` esté en ella. La regla del motor de `agent.settings` (el coordinador no se modifica a sí mismo; excluye al agente coordinador) no cambia: una llave externa no es el coordinador. Coste: una llave con auto-accept ya no puede asignar coordinador sin el usuario, algo que antes sí podía. La tarjeta lo dice.

**Tarjeta de aprobación del coordinador (lo que heredará):** al asignar a un agente como coordinador la tarjeta muestra, tal como están **ahora** (se recalcula en cada lectura, no es una copia de cuando se propuso), sus instrucciones y las skills que le aplican con la precedencia de la app (propia gana a compartida; las apagadas no cuentan), incluidas las de carpetas de proyecto asignadas (por nombre, sin rutas, etiquetadas «carpeta de proyecto»). **Nada se recorta:** se muestra el texto completo de cada skill y de las instrucciones, y lo que no se pudo leer se cuenta en la tarjeta. Todo se pinta como texto plano. El hash del contenido (`review.hash`) cubre las instrucciones y, de cada skill que aplica, origen, nombre, **descripción** y texto completo, más los problemas de lectura, con una codificación sin ambigüedad (JSON). **Qué se enlaza al hash y se muestra además:** el proveedor, modelo y nivel que el agente conserva al ser coordinador (un cambio de modelo tras mostrar la tarjeta también exige revisarla) y, de cada skill, **sus archivos adjuntos: el agente puede leerlos cuando los necesite** (los agentes con herramientas de archivos leen la carpeta de la skill cuando SKILL.md lo indica; una versión anterior de la tarjeta decía lo contrario y era falso, corregido). Cada archivo se lee **completo**: su SHA-256 entra en el hash y, si es texto de hasta 20.000 caracteres, el texto se muestra en la tarjeta; si no es texto o es largo se muestra su huella. **Lo que no se pudo mostrar no se oculta ni bloquea: se reconoce (decidido por el usuario).** La revisión lleva `notices`: skills propias que no se pudieron leer, lista de archivos adjuntos de una skill incompleta (enlaces, carpetas de más de 16 niveles, entradas ilegibles, más entradas de las que se recorren: `SkillFiles.incomplete`), un adjunto que no se puede leer, ya no es el listado (no se siguen enlaces; archivo normal dentro de la carpeta, mismo tamaño) o supera los 8 MiB de datos adjuntos (el tope se aplica durante la lectura), y los problemas de lectura de los orígenes (carpeta de proyecto ausente, SKILL.md ilegible, más de 50 skills…; origen y motivo, nunca rutas). Cada aviso nombra exactamente qué no se mostró y **nunca se fusionan** dos distintos (cada problema de lectura lleva una referencia sin ruta, p. ej. dos skills ilegibles son dos avisos). Un archivo adjunto demasiado grande para mostrar se sigue atando al hash: su contenido se resume en bloques (SHA-256 en streaming, sin cargarlo en memoria; hasta 64 MiB por archivo y 128 MiB por revisión, porque la tarjeta se consulta cada pocos segundos), así que cambiarlo cambia el hash. **Límite conocido:** lo que no se puede leer en absoluto, o supera esos topes, solo se avisa: su contenido no queda atado al hash y podría cambiar después del reconocimiento. **Cada origen se lee por separado:** si fallan las skills propias del agente (o sus interruptores), las del departamento y las de proyectos se siguen mostrando (como si ninguna estuviera apagada) con un aviso que lo dice, y la tarjeta no escribe «no tiene skills». **Aplicar exige el reconocimiento de esos avisos, también en el motor:** además del hash de lo mostrado, el cliente envía `noticesAck`, el hash de los avisos reconocidos; el motor lo compara dentro de la misma transacción de escritura (`inbound.noticesNotAcknowledged` si falta o no coincide) y un aviso nuevo exige un reconocimiento nuevo. En la tarjeta es **un solo paso** («He revisado los cambios y avisos»). Las skills **apagadas o reemplazadas** por otra del mismo nombre no aplican: se listan **solo por nombre** (`others`, con su estado) y forman parte del hash; su texto no se envía. Las skills activas siguen mostrándose completas. **Solo se bloquea (`unavailable`) cuando no hay nada válido que aprobar:** el agente o su departamento ya no existen o falla la consulta de las carpetas del departamento. Límite conocido: aunque se reconozcan, un agente con herramientas de archivos puede abrir archivos de sus carpetas que la tarjeta no pudo mostrar o que no aplican; por eso se avisan y se listan. Interfaz: `Proposals.tsx` con `Proposals.module.css`, español e inglés, comprobada en claro, oscuro y 420 px (capturas del spec `z-mcp-office`, prueba 6). Límite conocido: las skills son archivos y el propio usuario podría editarlas en la app a la vez, en el milisegundo entre la comprobación y el commit; las escrituras de las herramientas MCP sí están serializadas por el mismo bloqueo.

**Qué comprueba cada herramienta `propose_*` al ESCRIBIR (no al proponer), y si es dentro de la transacción de escritura** (vale igual para el botón Aplicar que para la aceptación automática; una propuesta vieja es vieja en ambos casos):

| Propuesta | Al escribir comprueba | Dentro de la transacción |
| --- | --- | --- |
| `instructions` | el agente existe, sigue en el departamento de la propuesta, texto base sin cambios, rol de coordinador (solo auto) | sí (escritura inmediata) |
| `setup` (modelo/nivel) | agente existe, mismo departamento, base sin cambios, no ocupado, reglas de modelo/nivel (antes de tomar el bloqueo, puede leer el cliente), rol (solo auto) | sí, salvo la lectura del cliente |
| `skill` (archivo en disco) | para un agente: existe y sigue en el departamento; para el departamento: existe. | sí: se mantiene el bloqueo de escritura desde la comprobación hasta que el archivo está escrito, así que el agente no se puede mover entremedias (mover necesita el mismo bloqueo); la BD no cambia, la transacción es solo el guardián. Hay una prueba que intenta el movimiento justo en esa ventana. |
| `flow` | departamento existe, sin flujo sin terminar, agentes del departamento y activos, no coordinador, **y el orden base sin cambios** | sí (antes la base se comparaba fuera: corregido) |
| `move` | el agente existe, **sigue en el departamento de origen de la propuesta** (si no, `stale`), flujo sin terminar, rol de coordinador (solo auto), nombre libre en el destino | sí (antes el origen se comprobaba fuera: corregido) |
| `coordinator` | agente en el departamento y activo, proveedor admitido, flujo sin terminar, base sin cambios; **nunca en auto** | sí para membresía y bloqueo (`set_coordinator_in`); en auto se retiene antes de escribir |

Huecos del mismo tipo encontrados en la revisión y corregidos: `skill` (solo comprobaba que el agente existiera), `move` (origen comprobado fuera de la transacción) y `flow` (base comparada fuera de ella). **Skills y coordinador:** cerrado (ver arriba): las skills del coordinador y todas las de departamento esperan el Aplicar del usuario con aceptación automática. La fila `skill` de la tabla ya refleja el bloqueo de escritura contra el movimiento y la promoción concurrentes (una prueba intenta cada una en la ventana).

**Interfaz:** `modules/inbound-mcp/ui/Proposals.tsx` muestra la propuesta `setup` (ahora / propuesto, aviso de nivel que se restablece, aviso de que es el coordinador, resultado de la verificación y aviso de sesión nueva), en español e inglés, con las clases `ib-*` existentes. `InboundSettings.tsx` lista las herramientas nuevas con su descripción en ambos idiomas.

**Pruebas:** `setup.rs` (4: lista del cliente, selección del usuario, cliente no disponible, `list_models`), `config.rs` (6 de modelo: crear con modelo y nivel válidos, incompatibles, omitidos y modelos con nivel integrado; cliente anterior que no envía campos; sin lista del cliente; asignar coordinador; propuesta, obsolescencia, ocupado, selección cambiada, agente local; el coordinador), contrato HTTP completo con un proveedor simulado (`server.rs`). **Los proveedores son simulados** (filas de la tabla y un catálogo inyectado solo en pruebas): en las pruebas nunca se inicia un cliente real ni se gasta cuota. **Resultado:** verde. TypeScript (`tsc`), pruebas de lógica de la interfaz (12) y `check-ui-styles` en verde.

**Verificación con clientes reales (2026-12-23, solo listar modelos, sin ningún turno ni prompt, con datos de app temporales):** Codex 0.172.0 lista gpt-6.3-astra (por defecto), gpt-6.2-astra, gpt-6.2-sol, gpt-6.1-terra, gpt-6.1-sol, gpt-6-astra, gpt-6-sol, **gpt-6-luna** y gpt-5.6-luna; **gpt-6-luna ofrece low, medium, high, xhigh y max** (no `ultra`), así que «GPT-6-Luna medium» es válido. Claude Code 2.1.352 lista opus, fable, sonnet y haiku (low…max). Antigravity (agy 1.6.3) lista modelos con el nivel integrado en el nombre (`gemini-helium-high`, `gemini-4-hydrogen-medium`…) y sin niveles aparte. A través del MCP real: `create_agent` con `codex`/`gpt-6-luna`/`medium` y `coordinator:true` se crea; `gpt-6-luna` + `ultra` se rechaza (`effortIncompatible`, ofrece low…max); un modelo inexistente se rechaza listando los reales; `claude`/`sonnet`/`medium` se crea; `antigravity` con nivel aparte se rechaza (`effortBuiltIn`).

**Limitaciones y verificación manual pendiente:** Antes de aceptar: con un token `write`, `list_models {"provider":"codex"}` en la máquina del usuario y `create_agent` con el modelo real que ofrezca; revisar la tarjeta en Tareas → Cambios propuestos en claro, oscuro y ventana estrecha (no se hizo captura con Computer Use, por la preferencia del usuario).

---

## Bloque B — Contexto completo de agentes

**Herramientas ampliadas** (lectura): 

- `list_agents` sigue **compacto**: id, nombre, proveedor, modelo, nivel, rol (`coordinator`/`worker`), `enabled`, `inFlow`, `flowStage`, tamaño de las instrucciones y cuántas skills propias tiene (`ownSkills`) y cuántas compartidas hay (`departmentSkills`). Sin instrucciones ni contenido de skills. Se conservan los campos anteriores.
- `get_agent {id, skills?}` añade el rol, su lugar en el flujo (posición, etapa, quiénes comparten etapa), las instrucciones y las **skills que le aplican**: las propias y las compartidas del departamento, con la precedencia de la app (la propia gana a una compartida del mismo nombre; una skill apagada por el agente no aplica). `skills`: `summary` (por defecto: nombre, descripción, estado `active|off|shadowed`, `shadowedBy`, tamaño), `full` (añade el contenido de las que aplican, acotado: 12.000 caracteres por skill y 60.000 en total, con `truncated`) o `none`.

Se reutiliza el catálogo existente (`skill_store::agent_skills_planned` / `skill_catalog::resolve`), no hay un segundo resolvedor. **Quedan fuera a propósito** las skills de las carpetas asignadas al departamento (`.agents/skills` dentro de proyectos del usuario): son archivos de sus proyectos, no configuración de la app. Tampoco se devuelven rutas, nombres de archivo, credenciales ni variables de entorno.

Ejemplo:
```json
{"name": "get_agent", "arguments": {"id": "a", "skills": "summary"}}
```
```json
{"id": "a", "name": "ana", "provider": "claude", "model": "m1", "effort": "high", "role": "worker",
 "flow": {"inFlow": true, "position": 1, "stage": 1, "sameStage": ["beto"]},
 "instructions": "…", "instructionsChars": 20,
 "skills": {"state": "read", "own": [{"name": "review", "status": "active", "appliesToAgent": true, "chars": 14}],
            "shared": [{"name": "review", "status": "shadowed", "shadowedBy": "agent", "appliesToAgent": false}, {"name": "style", "status": "active", "appliesToAgent": true}],
            "precedence": "An agent's own skill wins over a shared (department) skill with the same name; …"}}
```

**Permisos:** acceso `read`. Un agente de otro departamento responde `inbound.agentNotFound` a una llave de un departamento.

**Pruebas** (`config.rs`, 3 + contrato HTTP): contexto completo vs lista compacta; precedencia propia/compartida y skill apagada; límites de contenido; autorización; sin rutas ni carpetas asignadas; sin raíz legible → `skills.state: "unavailable"`. **Resultado:** verde.

**Limitaciones:** la entrega de skills al agente (presupuesto por turno, `delivery`) no se muestra. `get_agent` no lista skills de carpetas asignadas.

---

## Bloque C — Seguimiento incremental: `get_office_events`

**Herramienta añadida** (lectura, todas las llaves). Argumentos: `cursor`, `limit` (1–100, 50 por defecto), `types`, `department` (llave ancha). **Es una consulta (pull): la app no avisa a la herramienta y la descripción lo dice.** Sin cursor devuelve los eventos más recientes que la llave puede ver y un cursor que marca «ahora».

### Diseño y por qué hace falta almacenamiento nuevo

Se revisaron los registros existentes y ninguno ofrece una secuencia ordenada y duradera de la que reanudar: `inbound_log` solo anota llamadas de llaves; `agent_output` es un anillo **en memoria** (se pierde al reiniciar) con texto libre; y cada tabla guarda solo el estado **actual**. El diseño mínimo es **una tabla** (`inbound_events`, solo de añadir) escrita por **triggers de SQLite** sobre las tablas existentes (`inbound_items`, `plans`, `flows`, `inbound_proposals`, `agents`, `departments`):

- el evento se escribe en la **misma transacción** que el cambio (un cambio revertido no deja evento; uno confirmado siempre lo deja), venga de un botón de la app, del motor o de una herramienta MCP: no hay un segundo sistema que mantener ni ganchos que olvidar en el código;
- `seq` es `AUTOINCREMENT`: el orden es el de confirmación, un número no se reutiliza y sobrevive a reinicios;
- lo único que vive solo en memoria, una **aprobación pendiente** (`file_gate::wait_for_user`), la añade el motor con una clave de deduplicación;
- las demás duplicidades se evitan con una clave única (`request.received:<id>`, `plan.proposed:<id>`, `flow.started:<id>`, `approval.pending:<id>`, `config.created:<id>`); las transiciones de estado son únicas por naturaleza.

Cada evento lleva **solo** identidad estable (`id`), tipo, hora, departamento y `resource` `{type, id}`; nunca texto de la petición, del plan, salida de agentes ni rutas. Tipos: `request.received|accepted|rejected|expired|returned`, `coordinator.replied`, `plan.proposed|approved|discarded|superseded|returned`, `flow.started|failed|interrupted|resumed|finished|stopped` (`failed` e `interrupted` dejan la tarea **en pausa** hasta tu decisión), `approval.pending`, `config.created|changed|moved|removed` (con `fields`: qué campos cambiaron, nunca su contenido), `proposal.proposed|applied|rejected|failed`.

### Qué ve cada llave (se decide al LEER, con su acceso de ese momento)

- Sus propias peticiones, las respuestas del coordinador y sus propuestas: **solo esa llave**.
- Planes, flujos y aprobaciones: una llave de un departamento, los de su departamento (como `list_tasks`); una llave ancha, **solo los de tareas que sus peticiones originaron**.
- Cambios de configuración: solo con acceso `read`/`write`; en su departamento (todos para la llave ancha).
- Una llave revocada no puede llamar. Si pierde el acceso de configuración, deja de ver esos eventos aunque su cursor siga válido.

### Cursores, concurrencia, reinicios y retención

- Cursor **opaco**, ligado a la llave y a esta base de datos (un cursor de otra llave, inventado o de una base recreada → `inbound.cursorInvalid`); no muestra los números internos.
- Una sola instantánea de lectura por llamada: el cursor devuelto es el último evento entregado si hay más (`hasMore`) o el final de la instantánea (los eventos que la llave no puede ver se saltan, no se releen). Dos lectores ven el mismo `id` por evento; repetir una consulta da lo mismo.
- Reinicio de la app: el diario y los números persisten; el cursor sigue válido (prueba con el servidor detenido y vuelto a levantar).
- Retención: los **5.000** eventos más recientes y **30 días**. La poda ocurre al consultar, al preparar la base **y periódicamente (como máximo cada 10 minutos) desde el ciclo periódico del temporizador que el motor ya tiene siempre encendido (el bucle de la cola de tareas, `task_queue::run_loop`, cada tick; no solo al arrancar)**, así que el historial no crece sin límite aunque nadie consulte eventos. No se añadió ningún hilo ni temporizador nuevo. Una prueba ejecuta el bucle real de la cola y falla si se quita la llamada (se comprobó quitándola). Un cursor más viejo de lo conservado → `inbound.cursorExpired` (llamar a `get_office_status` y empezar sin cursor). Un cursor al día con el último evento retirado sigue sirviendo.
- Consultas repetidas: se aplica el límite por minuto de la llave (el mismo que usan los envíos) y la página nunca pasa de 100 eventos.
- Los triggers se quitan al inicio de la preparación del esquema y se recrean al final (`prepare`), para que ninguna migración futura que reconstruya una tabla o elimine una columna choque con ellos.

Ejemplo:
```json
{"name": "get_office_events", "arguments": {"cursor": "ev1.6799….146222c8f1", "limit": 4}}
```
```json
{"cursor": "ev1.…", "hasMore": true, "baseline": false, "timeZone": "UTC",
 "delivery": "pull: nothing is pushed to you; call again with the returned cursor to read what changed since",
 "events": [
  {"id": "evt_42e9bbae121ce41f", "type": "config.created", "at": "2026-12-23 21:41:03", "departmentId": "d1", "resource": {"type": "agent", "id": "063e…"}, "detail": {"provider": "codex"}},
  {"id": "evt_bcb81e6c29c5ca47", "type": "config.changed", "at": "2026-12-23 21:41:03", "departmentId": "d1", "resource": {"type": "agent", "id": "063e…"}, "detail": {"fields": ["model", "effort"]}},
  {"id": "evt_ee03452203d0399c", "type": "proposal.proposed", "at": "2026-12-23 21:41:03", "departmentId": "d1", "resource": {"type": "proposal", "id": "fbf1…"}, "detail": {"kind": "setup"}}],
 "retention": {"maxEvents": 5000, "maxAgeDays": 30}}
```

**Permisos:** cualquier llave; el contenido se filtra como arriba.

**Pruebas** (`events.rs`, 7 + contrato HTTP en `server.rs`): una fila por cambio, en orden, sin texto del trabajo y sin eventos por cambios que no son de estado; paginación exacta y baseline; aislamiento entre llaves y departamentos y cursor intransferible; eventos de configuración según acceso actual y sin contenido; propuestas privadas y agente movido en ambos departamentos; reinicio (preparar dos veces), cursor viejo, retención por cantidad y por edad, época distinta y aprobación pendiente una sola vez; **cuatro hilos escribiendo a la vez** dejan un diario estrictamente creciente y una lectura por páginas entrega cada evento una vez; contrato HTTP con reinicio del servidor, revocación y lecturas simultáneas. **Resultado:** verde.

**Limitaciones:** no hay suscripción ni notificación push (no se anuncia). Los cambios de configuración hechos a mano en la app también generan eventos (son cambios reales), por lo que `create_agent` con modelo produce `config.created` y luego `config.changed` (modelo y nivel). Una pausa de aprobación no genera un evento de «aprobación resuelta». Un cambio de contenido de la tarea sin cambio de estado no genera evento: usa `get_task_status`.

---

## Verificación manual pendiente

1. Prueba real con la app minimizada en Windows (heredada de las notificaciones): crear una petición MCP y comprobar que llega el aviso y que `get_office_events` la refleja (`request.received`).
2. Con un cliente real (Claude Code o Codex) y un token `write`: `list_models` de Codex, `create_agent` con el modelo y nivel que ofrezca (el caso «coordinador Codex GPT-6-Luna medium» depende de qué modelos liste **tu** cliente) y revisar la tarjeta en Tareas → Cambios propuestos.
3. Probar `get_office_events` con la app abierta durante un flujo real y con un cursor de un día anterior.

## Fuera de alcance (a propósito)

Notificaciones push/suscripciones, long-polling, cambiar el proveedor de un agente existente, leer skills de carpetas asignadas, eventos con contenido de tareas, y consultar cuota/modelos de proveedores sin cliente oficial (`grok`, `cursor`: sin catálogo; se aceptan solo con formato válido y se marcan `unverified`).
