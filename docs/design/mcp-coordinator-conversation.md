# Diseño: conversación con el coordinador y tareas activas vía MCP entrante

Estado: SOLO diseño (2026-12-19). **No se implementó ningún cambio de contrato.** Pendiente de que el usuario lo vea y lo apruebe.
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
| 6 | Recuperar la respuesta del coordinador | ◐ | Se recupera **el plan** (`get_plan`: objetivo, etapas, tareas, supuestos, riesgos, archivo Markdown). **No** se recupera su texto libre: ninguna herramienta lee mensajes de chat. En la prueba (sin UI abierta) el motor ni siquiera guarda ese texto: viaja al llamador de `planMessage`, y es la UI quien lo guarda en el chat. |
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
