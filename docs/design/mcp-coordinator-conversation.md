# Diseño: conversación con el coordinador y tareas activas vía MCP entrante

Estado: **IMPLEMENTADO (B1–B4), aprobado por el usuario el 2026-12-19** con un ajuste en B4 (ver sección 4). La tabla de la sección 1 describe el estado ANTES de implementar.
Evidencia de lo que existe hoy: `tests/e2e/z-mcp-coordinator.spec.ts` y `docs/evidence/mcp-coordinator/` (llamadas JSON-RPC reales contra el servidor MCP del motor, perfil aislado, agentes simulados, tokens y rutas redactados).

## 1. Qué se verificó (tabla de capacidades)

Leyenda: ✅ verificado con prueba automatizada · ◐ parcial · ✖ no existe (comprobado en el código y con la llamada real).

| # | Capacidad pedida | Estado | Qué se observó |
|---|---|---|---|
| 1a | Listar departamentos | ✅ | `list_departments` devuelve solo el departamento del token (`scope: department`) con id y nombre. |
| 1b | Identificar al coordinador | ◐ | `get_coordinator` devuelve id, nombre y proveedor del coordinador, si la planificación está activa y si hay flujo sin terminar. **Solo con un token con acceso de configuración «read»**: con un token por defecto la herramienta ni aparece en `tools/list` y llamarla da `inbound.configNotAllowed`. `list_departments` no dice quién coordina. |
| 1c | Autenticación | ✅ | Sin token o con token falso: HTTP 401 antes de ejecutar nada. |
| 2 | Enviar una tarea | ✅ | `submit_task` solo deja una solicitud `pending` en el Inbox del usuario; no inicia nada. Segunda llamada = otra solicitud separada (sin fusiones ni cambios silenciosos). |
| 3 | Aprobación | ✅ | El usuario acepta el Inbox en la app (el coordinador planifica) y luego aprueba el plan (segunda puerta). Ninguna herramienta MCP aprueba, detiene, reintenta ni edita. |
| 4 | Estado durante la ejecución | ✅ | `list_tasks` y `get_task_status` reflejan la tarea en curso (pasos, pausa por aprobación pendiente, subtareas, archivos). Una sola tarea, sin duplicados. |
| 5 | Pregunta de seguimiento al coordinador | ✖ | No hay herramienta. `ask_coordinator`, `send_message`, `send_instruction`, `get_messages`, `get_coordinator_reply` responden `inbound.unknownTool`. |
| 6 | Recuperar la respuesta del coordinador | ◐ | Se recupera **el plan** (`get_plan`: objetivo, etapas, tareas, supuestos, riesgos, archivo Markdown). **No** se recupera su texto libre: ninguna herramienta lee mensajes de chat. (Corrección: el turno de planificación sí guarda la respuesta como mensaje del chat general del departamento; lo que no existía era una vía MCP para leerla.) |
| 7 | Instrucción adicional a la tarea activa | ✖ | No existe herramienta. Lo único que puede hacer un cliente es `submit_task` otra vez: crea una solicitud **nueva y separada** que espera al usuario; la tarea en curso queda intacta (mismo plan, misma revisión). Las indicaciones sobre un paso (`steering`) solo las da el usuario en la app. |
| 8 | Resultado final | ✅ | `get_task_status` y `get_plan` de la tarea terminada corresponden a la petición original (estado `done`, pasos hechos, archivo de plan con «Result»). La solicitud extra sigue `pending`. |
| 9 | Permisos entre tokens | ✅ | Otro token del mismo departamento no ve el Inbox ajeno ni puede consultar su `inboxId` (`task.notFound`). |
| 10 | Vincular Inbox → plan | ◐ | `get_task_status(inboxId)` devuelve `planId` solo si el `request` del plan es **exactamente** el texto del item (`store::link_plan_in`). El coordinador reescribe `request` (en simulado, además, quita el marcador), así que el enlace queda vacío y el cliente debe encontrar el borrador por `list_tasks` (`reason: planDraft`). |

Qué queda sin verificar: clientes reales (Codex, Claude) ni modelos reales; la conducta con token `auto_accept`; el cuerpo exacto de lo que la UI guarda en el chat al aceptar.

## 2. Brechas y propuesta mínima

Principios: el usuario sigue siendo la única puerta de aprobación; ningún cambio sin que el usuario lo apruebe; todo lo que devuelva el servidor se marca como datos, no instrucciones; nada de estado de ejecución duplicado en el MCP (el motor sigue siendo la autoridad).

### B1. Enlace Inbox → plan frágil (sin cambio de contrato)
Guardar el id del item en el plan al crearlo (el turno de planificación ya conoce el item aceptado) en lugar de comparar texto. Es un arreglo interno: `get_task_status(inboxId).planId` se llena de forma fiable. Riesgo: bajo (migración sin esquema: columna protegida). Recomendado como primer paso.

### B2. Identificar al coordinador con un token por defecto (cambio aditivo)
Añadir `coordinator: {id, name} | null` y `planningOn` a cada entrada de `list_departments`. Solo id y nombre (no instrucciones, no modelo). Riesgo: revela el nombre del agente coordinador a un token sin acceso de configuración. Alternativa: dejarlo solo para tokens «read» (estado actual).

### B3. Leer la respuesta del coordinador (herramienta de solo lectura nueva)
`get_coordinator_reply {id}` (id = inboxId o planId del propio token). El motor guarda, por item aceptado, el último texto libre del coordinador (acotado, p. ej. 4 000 caracteres, sin adjuntos) en `inbound_items.reply` y lo devuelve marcado como dato. Solo items del propio token. Riesgos: filtración de contenido interno (mitigación: solo del item del token, límite de tamaño, sin leer el chat general), inyección de instrucciones hacia el cliente (mitigación: etiqueta `DATA_NOTE` como el resto), crecimiento de datos (límite y caducidad con el item a los 7 días).

### B4. Mensaje de seguimiento y de tarea activa (herramienta de escritura nueva, con puerta del usuario)
`send_followup {id, text}`, donde `id` es un inboxId o una tarea del propio token. **No actúa**: crea una solicitud de seguimiento en el Inbox (`kind: followup`, `parent: <id>`) que el usuario ve junto a la tarea y acepta o rechaza. Al aceptarla:
* si la tarea tiene un paso en ejecución o pausado: el texto se añade como indicación (`steering`) a ese paso (mecanismo existente `flow_store::add_steering_in`: va con el intento siguiente o actual reiniciado);
* si solo hay borrador de plan o planificación: va al coordinador como mensaje (`planMessage`, el plan vigente se sustituye por una revisión nueva que el usuario vuelve a aprobar);
* si la tarea ya terminó o el objetivo cambió: se rechaza con `inbound.staleTarget` y queda en el Inbox con el motivo.
Reglas: no hay modo automático en la versión 1 (ni siquiera con un token `auto_accept`), el límite de frecuencia es el del `submit_task`, el texto máximo es el mismo (64 KB del cuerpo, 8 000 caracteres de texto), una solicitud de seguimiento por tarea pendiente a la vez, y nunca aprueba ni salta una aprobación. Riesgos: confundir seguimiento con tarea nueva (se muestra enlazada a la tarea), objetivo obsoleto entre la solicitud y la aceptación (comprobación `stale` como en las propuestas), inyección de instrucciones de un cliente (el texto queda atribuido `[via <token>]` y pasa por las mismas puertas), spam (límite y un solo pendiente), carrera con un paso que termina (el motor decide al aceptar, no al enviar).

### Orden sugerido
B1 (sin contrato) → B2 → B3 → B4. B3 y B4 cambian el contrato MCP: `tools/list` crece (la prueba actual que fija la lista de herramientas se actualiza a propósito) y hay que actualizar `modules/README.md`, `FEATURES.md` y `get_app_context`.

## 3. Cómo se prueba hoy y qué se añadiría
Hoy: `tests/e2e/z-mcp-coordinator.spec.ts` (Playwright con servidor real y cliente JSON-RPC directo, agentes simulados) y los tests de `modules/inbound-mcp/server.rs` que ya fijan la lista de herramientas («no approve, stop, retry, edit or agent tool exists»). Con B1–B4 se añadirían pruebas Rust del enlace por id, del almacén de respuestas, de `send_followup` (pendiente, aceptación, objetivo obsoleto, límites) y se actualizaría la prueba de «lista exacta de herramientas».

## 4. Estado: implementado

Aprobado tal como estaba, con este ajuste en B4: la respuesta debe decir **explícitamente el destino y el momento de aplicación** y el motor debe **revalidar la tarea al aceptar**.

* **B1** `inbound_store::set_plan_in`: el turno de planificación de un item aceptado enlaza el borrador que dejó **por id** (nunca por texto). `get_task_status(inboxId).planId` es fiable; `link_plan_in` (por texto) queda solo como respaldo para items anteriores.
* **B2** `list_departments` añade `coordinator: {id, name} | null` y `planningOn` por departamento visible. Nada más del coordinador (ni instrucciones ni modelo).
* **B3** `get_coordinator_reply {id}`: `inbound_items.reply` (máx. 4.000 caracteres, sin caracteres de control) se guarda tras el turno; solo items del propio token (por inboxId o planId); nota «dato, no instrucciones». Los seguimientos tienen su propia respuesta.
* **B4** `send_followup {id, text, step?}` (`inbound-mcp/followup.rs`):
  * Respuesta: `applies = {to: step|coordinator, taskId, planRevision, step, agent, when: now|whenStepStarts|onRetry, effect, preview: true}`. `now` = el paso trabaja y se **reinicia ya** con la indicación (los archivos ya cambiados se conservan); `whenStepStarts` = el paso no ha empezado; `onRetry` = el paso falló y la indicación va con el siguiente intento, que solo el usuario lanza; `coordinator` = mensaje al coordinador (si cambia el plan, hay revisión nueva que el usuario aprueba de nuevo).
  * Revalidación al aceptar, en una transacción `IMMEDIATE`: misma ruta, misma revisión del plan, mismo flujo, mismo paso, flujo sin terminar. Si algo cambió: `status: rejected`, `outcome {result: refused, reason: staleTarget, why: planChanged|planClosed|stepChanged|taskFinished}` y no se aplica nada.
  * Duplicados y concurrencia: un seguimiento pendiente por token y tarea (mismo texto → mismo item, `duplicate: true`; otro texto → `inbound.followupPending`); dos «Aceptar» a la vez aplican una sola vez (probado con hilos sobre una base de archivo).
  * Sin modo automático (ni con `auto_accept`), sin herramienta que apruebe, detenga o reintente; el límite de frecuencia es el de `submit_task`; el texto máximo, 8.000 caracteres.
  * Elección de paso: sin `step`, si hay un solo paso activo (o, sin activos, un solo paso pendiente de la primera etapa abierta) se usa ese; si no, `inbound.ambiguousStep` lista los candidatos.
  * UI: la tarjeta del Inbox marca «Seguimiento», muestra el mismo destino y momento y cambia «Aceptar» por «Entregar»; una ruta de paso no depende de que el coordinador esté libre.

Ajustes posteriores (petición del usuario): **`send_followup` solo vale para tareas del mismo token** (su `inboxId` o el plan que el motor enlazó a su solicitud); otro token del mismo departamento, una tarea hecha en la app o un id inexistente reciben el mismo `task.notFound`. **Recuperación tras una caída del motor**: el seguimiento de paso se reclama y guarda su indicación en una sola transacción (ni se pierde ni se repite; si el reinicio inmediato del paso no llegó a pedirse, `outcome.restart = lost` y `when = onRetry`: va con el reintento del paso interrumpido); el de coordinador se reclama como `delivering` y pasa a `sent` cuando el turno del coordinador arrancó, así que una caída entre ambos puntos lo devuelve a pendiente y se revalida al aceptar de nuevo. **Modo automático**: con un token `auto_accept` la TAREA se acepta sola, pero el seguimiento queda pendiente (probado).

Límites conocidos: con varios pasos en paralelo hay que elegir `step`; el seguimiento a un paso que espera una aprobación lo reinicia, así que el agente volverá a pedir esa aprobación.
