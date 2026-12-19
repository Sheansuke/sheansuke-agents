# Diseño: migración de equipos a Sheansuke Agents vía MCP

Estado: SOLO diseño (2026-12-19). No se implementó nada. Autor: hilo de diseño, a petición de Sheansuke.

Qué leí (árbol de trabajo de `D:\DEVELOPMENT\projects\OWN\sheansuke-agents`, completos): `modules/orchestration/config_batch.rs`, `config_kinds.rs`, `docs/design/coordinator-config-writes.md`, `modules/inbound-mcp/server.rs`, `config.rs`, `store.rs`, `modules/orchestration/coordinator.rs` (solo `propose_config`, `config_action`, `user_asked`) y `coordinator-capabilities.md`.
Qué NO leí a fondo (solo por referencias cruzadas): `config_skills.rs`, `config_instructions.rs`, `config_settings.rs`, `flow_store.rs`, `plan_store.rs`, la UI (`Proposals.tsx`, tarjeta de batch). No ejecuté tests ni compilé. No pude ejecutar `git`, así que no sé si el árbol de trabajo coincide con `main` (p. ej. `get_app_context` con su sección `migration` aparece en el árbol; no verifiqué si está commiteado).

---

## 1. Diagnóstico del código actual

Hay DOS mecanismos de escritura de configuración, con garantías distintas y ninguno sirve tal cual para migrar un equipo.

### 1.1 Batches del coordinador (`config_batch.rs`)

Es el mecanismo bueno: transaccional de cara al usuario, con vista previa, hash de estado, Undo y log.

- Tablas `config_batches` / `config_changes` (before/after/undo/hash por cambio). Un único batch `pending` por departamento (índice único parcial `config_batches_one_pending`).
- Trait `Executor` (`validate`, `state_hash`, `describe`, `apply`, `undo`, `problems`, `flags`, `editable`, `normalize`, `targets`, `creates`/`references`). Kinds registrados en `executor()`: `flow.layout`, `agent.create`, `skill.create`, `skill.edit`, `agent.settings`, `agent.instructions` (+ `demo.setting` solo en debug/tests).
- `propose_in` valida todo, calcula `revision` (firma del flow + hashes) y guarda; NO aplica. `apply_checked_in` exige: batch `pending`, switch `config_writes` activo, sin flow sin terminar (`flow.locked`), selección coherente con `depends_on`, no `stale`, sin `problems`, detector (`flags`) confirmado con segundo tick. Aplica en orden y, si uno falla, deshace los anteriores en orden inverso (`rollbackIncomplete` si el deshacer también falla).
- Reutilización de agentes: `agent.create` con `copyFrom` (agente del departamento o de un cambio anterior del mismo batch), `references()` crea dependencias automáticas, `normalize()` congela `scratch`.
- Nunca borra: el Undo de una creación manda el agente a la papelera restaurable (`agent_deletion::delete_in`).
- Solo clics del usuario llegan a Apply/Undo/Dismiss (`coordinator.rs::config_action`; ninguna tool MCP ni auto-run los llama).

Límites que chocan con una migración (todos verificados en código):

| Límite | Dónde | Efecto en una migración |
|---|---|---|
| `MAX_CHANGES = 10` | `config_batch.rs` | Un equipo de 4 agentes con 1-2 Skills cada uno + layout ya son 9-13 cambios. |
| `MAX_BATCH_TEXT = 40_000` chars | idem | Un Skill llega a 12.000 chars: 4 Skills grandes rompen el tope. |
| `USER_ASKED_KINDS` = `skill.create/edit`, `agent.settings`, `agent.instructions` solo si `link.user_asked` | `coordinator.rs` (`propose_config`) | Un origen "inbound/MCP" NO puede proponer Skills ni editar instrucciones. Solo `agent.create` (con `instructions`) y `flow.layout` pasan. |
| Switch `departments.config_writes` + coordinador activo y existente (`config_writes_in`) | idem | En un departamento vacío no hay coordinador, así que el switch no se puede encender (`plan.noCoordinator`). Chicken-and-egg para "migrar a un departamento nuevo". |
| Un solo pending por departamento | índice único | Una migración en "olas" no cabe: la 2ª ola espera a la 1ª. |
| No hay `department.create`, ni `coordinator.set` | `executor()` | No se puede crear el departamento ni asignar coordinador desde un batch. |
| Sin clave de idempotencia | `propose_in` genera `uuid` siempre | Un reintento de red tras timeout crea otro batch (o falla con `config.pending`, sin poder saber si el primero es el mío). |
| Aplicación sin "claim" atómico | `apply_checked_in` lee `status`, aplica, y solo al final hace `UPDATE ... status='applied'` | Dos Apply concurrentes en conexiones distintas podrían pasar ambos el chequeo `pending` (lo deduzco de la lectura; no lo probé). Compárese con `claim_proposal_in` del lado inbound, que sí tiene `applying`. |
| Sin diario de intención | los efectos se registran en `config_changes` solo tras terminar todos | Si la app muere a mitad (agentes ya creados, archivos de Skill ya escritos), el batch queda `pending` con efectos parciales; un reintento choca con `nameTaken`/`skillExists`. |

### 1.2 MCP de entrada (`inbound-mcp/`)

- Servidor Streamable HTTP en 127.0.0.1 (puerto 4391 por defecto), solo `POST /mcp`, sin `Origin`, Host verificado, `Bearer` comparado por hash SHA-256, cuerpo ≤ 64 KB (`server.rs`). Apagado por defecto.
- Tokens con alcance `Department(id)` o `All` y nivel `Config::{None, Read, Write}` (`store.rs`). Límites por token: cooldown/burst de creación, `calls_per_min`, `max_proposals` (techo duro `HARD_PENDING_PROPOSALS`), techos fijos `MAX_OUTSIDE_AGENTS = 100`, `MAX_OUTSIDE_DEPARTMENTS = 100`.
- Tools de lectura: `list_departments`, `list_tasks`, `get_task_status`, `get_plan`, `list_agents`, `get_agent` (incluye instrucciones completas), `get_flow`, `get_coordinator`, `get_proposal_status`, `list_providers` (con cuota), `get_app_context` (incluye guía `migration` y `limitations`).
- Escritura DIRECTA (sin Apply): `create_department` (vacío, solo token `All`) y `create_agent` (instrucciones vacías, sin Skills, INACTIVO; `coordinator:true` además archiva una propuesta de coordinador).
- Escritura por PROPUESTA (tabla `inbound_proposals`, una fila por cambio): `propose_set_instructions`, `propose_add_skill`, `propose_set_flow`, `propose_set_coordinator`, `propose_move_agent`. Cada una con `base_hash` (`inbound_config.rs::apply_kind` devuelve `inbound.stale` si cambió) y claim atómico `pending → applying` (`claim_proposal_in`).
- Nunca expuesto, a propósito: carpetas/rutas, aprobaciones, reglas de archivos, servidores MCP y secretos, rutas/logins de proveedor, borrar, modelo por defecto, tokens, arrancar/parar flows.
- Auto-accept por token (`who.auto`): aplica las propuestas al llegar. Es un modo explícito del usuario.

Límites para migrar con este mecanismo:

1. Orden obligado y no atómico: hay que `create_agent` (directo, queda creado aunque el resto falle) antes de poder `propose_*` sobre él. Un fallo a mitad deja agentes huérfanos inactivos sin que nada los agrupe.
2. N tarjetas sueltas (una por instrucciones, por Skill, por flow…), sin vista de conjunto, sin dependencias, sin Undo por lote.
3. Sin idempotencia: `insert_proposal_in` siempre crea; `create_agent` repetido falla con `invalidAgent` (seguro pero opaco).
4. No puede crear Skills de un agente aún inexistente, ni elegir provider/modelo/effort de agentes existentes (limitación declarada en `limitations`), ni hace "reuse" explícito.
5. Cap de pendientes por token compartido entre tipos: una migración mediana lo agota.
6. Inconsistencia a vigilar (verificar): `visible_agent` no excluye al coordinador, así que `propose_set_instructions` podría apuntar al coordinador, mientras la regla de diseño del batch es "el coordinador nunca se modifica a sí mismo".

### 1.3 Qué mapea a qué

| Elemento a migrar | Batch (reutilizable) | Inbound (reutilizable) | Brecha |
|---|---|---|---|
| Departamento | — | `create_department` (token `All`, vacío) | No idempotente por nombre; no está en el batch |
| Coordinador | — (no puede modificarse a sí mismo) | `propose_set_coordinator`, `create_agent coordinator:true` | Falta kind en batch; falta política de instrucciones del coordinador |
| Agente + proveedor/modelo/effort | `agent.create` (provider/model/effort sugeridos, `problems` si no disponible, editables en la tarjeta) | `create_agent` (solo provider) | Reuso de existentes solo por `copyFrom` (copia), no "reutilizar tal cual / actualizar" |
| Instrucciones | `agent.create.instructions`, `agent.instructions` (user_asked) | `propose_set_instructions` | `agent.instructions` bloqueado para origen no-usuario |
| Skills de texto | `skill.create/edit` (user_asked; agente de un `agent.create` previo permitido) | `propose_add_skill` (agente o departamento) | Bloqueado para origen no-usuario; Skills de departamento no están en batch |
| Etapas secuenciales y paralelas | `flow.layout` (stages, hasta 12 etapas/30 agentes; referencia agentes del propio batch) | `propose_set_flow` (≤20 etapas) | Ya cubierto |
| Pendiente manual | — | — | Nada lo representa hoy; `get_app_context.limitations` lo dice solo en texto |

---

## 2. Arquitectura recomendada

### 2.1 Idea central

Una migración es UN batch `source = "migration"` del pipeline existente (`config_batch.rs`), con una "puerta MCP" fina por delante. Se reutiliza todo lo que ya es sólido (executors, hash guards, Undo, flags, detector de secretos, tarjeta) y se añade lo mínimo que falta:

```
Claude/Codex ──MCP──▶ migration_preview (puro, sin escritura)
                 └──▶ migration_submit  (idempotente) ──▶ config_batches(source='migration', pending)
                                                              │  (el usuario ve UNA tarjeta agrupada por agente)
                                          clic del usuario ──▶ apply_checked_in (con diario) ──▶ applied
Claude/Codex ──MCP──▶ migration_status / migration_verify (solo lectura)
```

Reglas que NO cambian: nada se aplica solo, Apply/Undo/Dismiss solo por clic, nada borra, nada de carpetas/guardrails/MCP servers/aprobaciones/secretos.

### 2.2 Qué hay que añadir (mínimo)

1. **Kinds nuevos de executor** (en `config_kinds.rs` o archivo nuevo `config_migration.rs`, registrados en `executor()`):
   - `coordinator.set { agent, planning }`: envuelve `plan_store::set_coordinator_in` / `set_enabled_in` (exactamente lo que hace `inbound_config.rs::apply_kind` rama `"coordinator"`), con `state_hash` = `coordinator_hash`. Undo restaura el coordinador anterior.
   - `agent.reuse` (opcional, ver 4): marca un agente existente como "reutilizado" sin escribir nada (aparece en la tarjeta como fila informativa, siempre tickeada, no-op). Evita tratarlo como creación.
   - `skill.create` para Skills de **departamento** (hoy solo del agente) — SOLO si el usuario lo decide (ver decisiones).
2. **Origen `migration` con política propia**: en lugar de `link.user_asked`, `propose_in` recibe un `Origin::{Coordinator{user_asked}, Migration}`. `Migration` permite `skill.create`, `agent.instructions`, `agent.settings`, `coordinator.set`, `agent.create`, `flow.layout`; NUNCA `skill.edit` sobre agentes con trabajo del usuario sin `baseHash` calculado por la app (ver 4.2), y NUNCA el coordinador existente como objetivo de edición.
3. **Límites propios de migración** (constantes separadas, no tocan los del coordinador): `MAX_MIGRATION_CHANGES` (propuesta 40), `MAX_MIGRATION_TEXT` (propuesta 120.000), con la tarjeta agrupada por agente para que siga siendo legible.
4. **Puerta de activación distinta del switch `config_writes`**: ver decisión D1. Propuesta: el batch de migración requiere (a) token con `Config::Write` y bandera nueva `migration` en el token, (b) clic de Apply del usuario; NO requiere `config_writes` ni coordinador previo. `state_with`/`apply_checked_in`/`edit_in` aceptan `config_writes_in(...) || batch.source == "migration"`.
5. **Idempotencia**: tabla `migration_runs` (ver 5).
6. **Diario de aplicación y claim atómico**: columna guardada `applying_at` en `config_batches` (patrón `ensure_config_batches` con `pragma_table_info`; NO se toca el `CHECK(status IN ...)`, así no hay reconstrucción de tabla ni subida de versión de esquema) + fila `config_changes.applied=2` ("intención registrada") antes de ejecutar cada executor.

### 2.3 Alternativas evaluadas

| Alt. | Descripción | Pros | Contras | Veredicto |
|---|---|---|---|---|
| **A (recomendada)** | Batch `source=migration` + 4 tools MCP (preview/submit/status/verify) | Reutiliza Undo, hashes, detector, tarjeta; una sola decisión del usuario; atómico de cara al usuario | Hay que tocar `config_batch.rs` (límites, origen, diario) y añadir 1-2 kinds | Elegida |
| B | Encadenar las tools actuales (`create_agent` + `propose_*`) con un wrapper | Cero cambios de motor | N tarjetas, sin atomicidad ni Undo por lote, huérfanos al fallar, sin idempotencia, agota `max_proposals` | Descartada (es lo que ya existe y es lo que duele) |
| C | Importar un archivo manifiesto por la UI (sin MCP), el coordinador lo interpreta | Sin superficie de red nueva | El usuario pidió explícitamente que Claude/Codex migren por MCP; el coordinador in-app no ve el origen | Útil como complemento futuro (mismo manifiesto, otra puerta) |
| D | Dar a la tool MCP capacidad de aplicar (auto) | Cero fricción | Rompe la regla "nunca automático" y el modelo de amenaza (inyección desde archivos de origen) | Descartada |

---

## 3. Contrato MCP propuesto

Cuatro tools nuevas. Todas dentro del alcance del token (un token de un departamento solo ve el suyo). `migration_preview`, `migration_status`, `migration_verify` son solo lectura (`readOnlyHint: true`). `migration_submit` no aplica nada: crea UNA propuesta pendiente. **No existe tool de apply, undo, dismiss ni edit.**

### 3.1 Manifiesto `sheansuke.migration/1`

Datos puros, JSON, sin rutas, sin comandos, sin secretos.

```json
{
  "schema": "sheansuke.migration/1",
  "idempotencyKey": "7d9f2b0e-3c1a-4c55-9d1e-0a6f6a1b2c3d",
  "source": { "tool": "claude-code", "label": "Equipo de contenido (carpeta .claude/agents)" },
  "department": { "id": "dep_123", "name": "Content Studio" },
  "agents": [
    {
      "ref": "lead",
      "name": "Lead",
      "role": "coordinator",
      "provider": { "preferred": "claude", "fallback": ["codex"], "model": null, "effort": "high" },
      "instructions": "Planificas el trabajo y repartes tareas...",
      "skills": []
    },
    {
      "ref": "writer",
      "name": "Writer",
      "role": "worker",
      "provider": { "preferred": "claude", "fallback": [], "model": "claude-sonnet-5-5", "effort": "medium" },
      "instructions": "Escribes borradores claros...",
      "skills": [
        { "name": "short-form-storytelling", "description": "Guion corto con gancho claro.", "body": "Usa un gancho en la primera línea..." }
      ],
      "reuse": { "match": "name", "onExisting": "update_instructions" }
    },
    {
      "ref": "reviewer",
      "name": "Reviewer",
      "role": "worker",
      "provider": { "preferred": "codex", "fallback": ["claude"] },
      "instructions": "Revisas coherencia y estilo...",
      "reuse": { "match": "name", "onExisting": "keep" }
    }
  ],
  "flow": { "stages": [["writer"], ["reviewer"]] },
  "manual": [
    { "agentRef": "writer", "kind": "folders", "note": "El origen apuntaba a una carpeta de proyecto; asignarla en la UI." },
    { "agentRef": "reviewer", "kind": "mcp_server", "note": "El origen usaba un servidor MCP de búsqueda; configurarlo en Settings." },
    { "agentRef": "writer", "kind": "skill_resources", "note": "La Skill 'short-form-storytelling' tenía 2 archivos de apoyo que no se migran." }
  ]
}
```

Reglas del manifiesto (validadas por la app, no por el prompt):
- Referencias entre agentes SOLO por `ref` (no por id), únicas, `[a-z0-9_-]{1,32}`. `flow.stages` y `manual.agentRef` usan `ref`.
- `role: "coordinator"`: como máximo uno. Los demás son `worker`.
- `provider.preferred` + `fallback` son SUGERENCIAS; el modelo exacto también. El usuario decide en los desplegables existentes (`editable: provider, model, effort`); si nada está disponible → `problems` que bloquea Apply (comportamiento ya existente en `setup_problems`).
- `instructions` ≤ 8.000 (`MAX_INSTRUCTIONS_CHARS`); Skill: nombre, descripción ≤ 1.024, cuerpo ≤ 12.000, ≤ 30 por agente (`skill_catalog`).
- `manual[].kind` ∈ `folders | guardrails | mcp_server | permissions | skill_resources | exact_model | auth | other`. `note` es texto plano ≤ 500 chars, mostrado como texto, sin enlaces activos; pasa por `scan_text` y, si huele a secreto, se rechaza todo el manifiesto.
- Campos desconocidos → error (`migration.unknownField`), para no aceptar en silencio rutas/credenciales.
- Tamaño total del manifiesto ≤ lo que quepa en el cuerpo de 64 KB del servidor (`MAX_BODY`). Si no cabe: ver riesgos (R5).

### 3.2 `migration_preview` (solo lectura, sin estado)

Entrada: `{ "manifest": {...} }`. Sin efectos: no escribe ni reserva nada.

Salida (resumen):
```json
{
  "planHash": "sha256:…",
  "department": { "resolved": "dep_123", "exists": true },
  "items": [
    { "itemId": "agent:lead",   "kind": "agent.create",       "action": "create",   "problems": [], "flags": [] },
    { "itemId": "agent:writer", "kind": "agent.instructions", "action": "update",   "diff": {"added": 4, "removed": 1}, "needsConfirm": false },
    { "itemId": "agent:reviewer","kind":"agent.reuse",        "action": "reuse",    "reason": "name match, onExisting=keep" },
    { "itemId": "skill:writer/short-form-storytelling", "kind": "skill.create", "action": "create", "flags": ["url"] },
    { "itemId": "flow", "kind": "flow.layout", "action": "set", "stages": [["Writer"],["Reviewer"]] },
    { "itemId": "coordinator", "kind": "coordinator.set", "action": "set" }
  ],
  "providers": [{ "ref": "writer", "resolved": "claude", "model": "claude-sonnet-5-5", "available": true }],
  "manual": [ { "agentRef": "writer", "kind": "folders", "status": "manual_required" } ],
  "wouldBeNoop": false,
  "limits": { "changes": 9, "maxChanges": 40, "textChars": 14200, "maxTextChars": 120000 }
}
```
Errores con frase clara (patrón `config_batch::explain`). `planHash` = SHA-256 del manifiesto normalizado + `revision` actual del departamento: cambia si el equipo cambia, y es lo que `submit` compara.

### 3.3 `migration_submit` (idempotente; NO aplica)

Entrada: `{ "manifest": {...}, "planHash": "sha256:…" }` (el `idempotencyKey` va dentro del manifiesto).
Comportamiento:
1. Revalida y recalcula `planHash`; si no coincide → `migration.planChanged` (volver a hacer preview).
2. Busca `(token_id, idempotencyKey)` en `migration_runs`:
   - no existe → crea el batch `pending` + fila en `migration_runs`, devuelve `{migrationId, batchId, status:"pending"}`;
   - existe y mismo `planHash` → devuelve el mismo `migrationId` y su estado actual (aplicado, rechazado, pendiente…), SIN crear nada;
   - existe y distinto `planHash` → `migration.keyReused` (usar otra clave).
3. Si el departamento ya tiene otro batch pending (de otra fuente) → `config.pending`, sin pisar nada.
4. Registra en el Output (`config.proposed`, solo conteos) y notifica al usuario.
Respuesta: `{"migrationId":"mig_…","batchId":"…","status":"pending","items":9,"note":"Nada cambia hasta que el usuario pulse Apply en la tarjeta de migración."}`.

### 3.4 `migration_status` (solo lectura)

Entrada `{ "migrationId" }`. Salida: `status ∈ pending | applied | partially_applied | rolled_back | failed | dismissed | stale | undone`, y por ítem `pending | applied | skipped_by_user | failed(reason) | user_adjusted | manual_required`. Solo del propio token.

### 3.5 `migration_verify` (solo lectura, con evidencia)

Entrada `{ "migrationId" }`. La app relee el estado real y compara contra los hashes esperados de cada ítem:
```json
{
  "migrationId": "mig_…",
  "verdict": "complete_with_manual_items",
  "items": [
    { "itemId": "agent:writer", "result": "match", "evidence": {"instructionsHash": "…", "chars": 612} },
    { "itemId": "skill:writer/short-form-storytelling", "result": "match", "evidence": {"skillHash": "…"} },
    { "itemId": "agent:lead", "result": "user_adjusted", "evidence": {"field": "provider", "expected": "claude", "actual": "codex"} },
    { "itemId": "flow", "result": "drift", "reason": "The user changed the stages after Apply" }
  ],
  "manualRemaining": [ { "agentRef": "writer", "kind": "folders" } ],
  "notClaimed": ["Skill resource files", "guardrails", "working folders", "MCP servers"]
}
```
`verdict` ∈ `complete | complete_with_manual_items | incomplete | drifted | not_applied`. La tool NUNCA devuelve `complete` si hay ítems sin aplicar o manuales; el prompt de la tool dice al modelo que no afirme "migración completa" sin este veredicto (alinea con `get_app_context.migration`).

### 3.6 Errores nuevos (códigos estables, frases para el modelo)

`migration.disabled` (token sin bandera), `migration.unknownField`, `migration.invalidRef`, `migration.duplicateRef`, `migration.tooManyChanges`, `migration.tooMuchText`, `migration.planChanged`, `migration.keyReused`, `migration.secretInText`, `migration.noSuchMigration`, más los `config.*` existentes (`config.pending`, `flow.locked`, …) pasando por `explain`.

---

## 4. Vista previa, reutilización, aprobación y aplicación

### 4.1 Vista previa

- Del lado del llamador: `migration_preview` (3.2).
- Del lado del usuario: la tarjeta de batch existente (texto completo, diff antes/después, `problems`, `flags`, dependencias, desplegables de provider/model/effort) con dos añadidos de UI: **agrupación por agente** (agente → instrucciones → Skills) y una sección **"Pendiente manual"** (lista de `manual[]`, no seleccionable, con el motivo) más el origen (`source.tool`, `label`, nombre del token). Nada de lo del manifiesto se ejecuta ni se interpreta: es texto.
- Cada fila marcada por el detector (`scan_text`: URL, comandos, archivos de credenciales, frases de inyección, blobs) exige el segundo tick; un secreto bloquea Apply (comportamiento actual de `skill_kinds`/`instructions_kinds`).

### 4.2 Reutilización de agentes existentes

La app, no el modelo, decide la acción comparando con el estado real (el llamador solo expresa intención):

| Situación | Acción | Kind |
|---|---|---|
| No existe agente con ese nombre (comparación por `chat_storage::agent_handle`, igual que @menciones) | crear | `agent.create` (+`instructions`, provider sugerido) |
| Existe, `onExisting: keep` | reutilizar sin tocar | fila informativa `agent.reuse` (no-op) |
| Existe, `onExisting: update_instructions` y el texto difiere | actualizar | `agent.instructions` con `baseHash` calculado POR LA APP al hacer preview/submit (el llamador no puede falsearlo) |
| Existe, texto idéntico | no-op | `agent.reuse` (`wouldBeNoop`) |
| Existe y es el coordinador del departamento | nunca se edita | `config.coordinatorSelf` (regla 10.5.1) |
| Skill con ese nombre ya existe en el agente | idéntica → no-op; distinta → `skill.edit` con `baseHash` de la app | solo si `onExisting: update_*` |
| Nombre en otro departamento | no se reutiliza (el batch es por departamento) | informativo |

Nunca se empareja por proveedor ni por similitud de texto. `copyFrom` queda para agentes nuevos que el usuario quiera clonar, no para migrar.

### 4.3 Aprobación

1. El usuario recibe la notificación de escritorio ya existente (`notify_config`) y ve la tarjeta de migración (con "Revisar").
2. Marca/desmarca ítems; las dependencias (`depends_on` automáticas por `references()`) impiden aplicar una Skill sin su agente o el layout sin sus agentes.
3. Ajusta provider/modelo/effort en los desplegables si hay `problems`.
4. **Apply** es un clic en la app: ninguna tool lo llama, ni auto-accept (`who.auto`) ni auto-run. Decisión D5: los tokens con auto-accept NO pueden usar `migration_submit` (devuelve `migration.autoAcceptNotAllowed`).

### 4.4 Aplicación

Orden fijo y determinista: (1) agentes `agent.create` en orden de `ref`, (2) `agent.instructions`/`agent.settings` de existentes, (3) `skill.create/edit`, (4) `coordinator.set`, (5) `flow.layout` al final (referencia agentes ya creados). Se reutiliza `apply_checked_in` con las mejoras de 2.2.6.

---

## 5. Idempotencia y recuperación ante reintentos

### 5.1 Tres niveles

1. **Clave de idempotencia** (`idempotencyKey`, UUID del llamador, dentro del manifiesto) + `planHash`. Tabla nueva `migration_runs(id, token_id, idempotency_key, plan_hash, batch_id, department_id, created_at)` con `UNIQUE(token_id, idempotency_key)`. Tablas simples creadas bajo demanda (mismo patrón que `ensure_config_batches`), sin subir versión de esquema: una build antigua abre la base sin leerlas.
2. **Convergencia de ejecutores**: cada executor, al aplicar, comprueba si el estado deseado ya existe (agente con ese nombre y mismas instrucciones, Skill idéntica, mismas etapas) y entonces es no-op en lugar de error. Así una re-ejecución tras un fallo parcial converge. Hoy `agent.create` falla con `nameTaken` y `skill.create` con `skillExists`; en origen `migration` esos casos se tratan como "ya hecho si coincide con lo esperado" (comparando contra el `state_hash`/`after_hash` guardado), y como conflicto real si difiere.
3. **Re-migrar con otra clave**: el preview calcula contra el estado actual; si todo ya coincide devuelve `wouldBeNoop: true` y `submit` responde `migration.nothingToDo` sin crear batch.

### 5.2 Casos de reintento

| Caso | Resultado |
|---|---|
| Timeout de red en `submit`, el llamador reintenta con la misma clave | Mismo `migrationId`; sin batch duplicado |
| `submit` tras Apply del usuario, misma clave | Devuelve el estado `applied` (el llamador sabe que ya está), no crea nada |
| Misma clave, manifiesto distinto | `migration.keyReused` |
| Otra clave mientras hay un pending propio | `config.pending` (apuntando al `migrationId` vigente) |
| Usuario rechaza (Dismiss) y llamador reintenta con la misma clave | Devuelve `dismissed`; para reproponer hace falta clave nueva (evita insistir tras un "no") |
| Batch caducado/stale (el equipo cambió) | `migration_status: stale`; el llamador hace `preview` de nuevo y `submit` con clave nueva |

---

## 6. Fallos parciales y concurrencia

### 6.1 Fallos parciales

Garantías actuales: si un executor falla, se deshacen los anteriores en orden inverso; si eso falla → `config.rollbackIncomplete`. Huecos y arreglos propuestos:

1. **Diario de intención** (nuevo): antes de cada `exec.apply` se escribe `config_changes.applied=2` (+ `undo` preparado cuando se pueda). Al arrancar la app (y antes de `state_in`), un recuperador revisa batches con `applying_at` y sin `applied_at`:
   - todos los ítems `applied=1` y falta solo el `UPDATE status` → completar a `applied`;
   - ítems en `applied=2` → comprobar con `state_hash` si el efecto existe: si existe y coincide con lo esperado → marcar `applied=1`; si no → dejarlo pendiente;
   - si quedan ítems sin aplicar → estado visible **"parcialmente aplicada"** con botones del usuario: *Reintentar lo pendiente* (re-ejecución convergente) o *Deshacer lo aplicado* (`undo_in` sobre los `applied=1`).
2. **Estado `partially_applied`** visible también por `migration_status` (no se llama "completa" jamás).
3. Skills son archivos (no transaccionales con SQLite): el Undo de `skill.create` ya los manda a la papelera de Skills; el recuperador debe tratar "carpeta de Skill existe y hash coincide" como hecho.
4. Agentes creados nunca se borran definitivamente: Undo → papelera restaurable (`agent_deletion::delete_in`), también en el rollback.

### 6.2 Concurrencia

| Riesgo | Mitigación |
|---|---|
| Dos Apply a la vez (doble clic, dos ventanas) | Claim atómico: `UPDATE config_batches SET applying_at=? WHERE id=? AND status='pending' AND applying_at IS NULL`; `changes() != 1` → `config.alreadyApplying`. Cubre el hueco detectado en 1.1. |
| Flow arrancando mientras se aplica | `flow.locked` ya bloquea Apply si hay un flow sin terminar; añadir recomprobación DENTRO de la transacción/claim y que el arranque de un flow compruebe `applying_at` del departamento. |
| Usuario edita el equipo en Settings entre preview y Apply | `revision` (flow + hashes de cada cambio) → `config.stale`; nada se aplica desde una propuesta vieja (ya existe). Un `migration_verify` posterior marca `user_adjusted`/`drift`. |
| Dos tokens/llamadores migrando al mismo departamento | Índice único de un solo pending por departamento: el segundo recibe `config.pending`. |
| Agente ocupado (turno directo) | `agentBusy` ya bloquea Apply para esa fila. |
| Reintento del llamador en paralelo con la misma clave | `UNIQUE(token_id, idempotency_key)`: el segundo `INSERT` falla y se resuelve devolviendo la fila existente. |

---

## 7. Verificación del resultado

Dos planos:
1. **Para el llamador**: `migration_status` + `migration_verify` (3.4, 3.5): relectura real y comparación por hash, con veredicto honesto y lista `notClaimed` explícita (resources de Skills, guardrails, carpetas, servidores MCP, auth, modelo exacto no disponible).
2. **Para el usuario**: la tarjeta aplicada muestra el resumen ("N creados, M reutilizados, K manuales"), entra en el Output panel (solo conteos, nunca texto), conserva Undo por batch con guardas de hash y el "Restaurar versión anterior" ya existente para instrucciones/Skills editados, y el botón Accept para dar por buena la migración.
3. El flujo recomendado para el cliente MCP (se documenta en `get_app_context.migration`): `get_app_context → list_departments/list_agents/get_flow/list_providers → migration_preview → (mostrar al usuario) → migration_submit → pedir al usuario que revise y pulse Apply → migration_status hasta applied → migration_verify → informar aplicado/pendiente/manual`.

---

## 8. Permisos y datos que NO se exponen

- No hay parámetros de ruta ni de carpeta en ninguna tool nueva; `manual[]` es texto y nunca se interpreta.
- No se tocan: guardrails, carpetas asignadas, permisos/aprobaciones, servidores MCP y secretos, rutas/logins de proveedor, switches (incluidos `config_writes`, auto-run, auto-accept), tokens, borrados.
- Alcance de token respetado: un token de un departamento no ve ni escribe otro; `create_department` sigue siendo solo `All` y no forma parte de `submit` (el departamento ya debe existir; si no, el llamador usa la tool actual).
- `migration_verify` y `status` devuelven hashes, longitudes y estados, no textos de otros departamentos ni de agentes ajenos a la migración.
- Todo texto del manifiesto es dato no confiable: detector `scan_text` (URLs, comandos, `.env`/`id_rsa`/`auth.json`, frases de inyección, blobs), doble confirmación y bloqueo ante secretos, texto completo visible antes de Apply.
- Límite de ritmo: `calls_per_min` del token y un tope propio de submits pendientes (1 migración pending por departamento).

---

## 9. Checklist de implementación (PRs pequeñas, ramas `feature/<nombre>`, PR a `main`)

Cada paso con sus tests; verificado en vivo con un modelo real antes del último.

1. [ ] **`feature/migration-manifest`** — módulo puro `migration_manifest.rs`: tipos serde `deny_unknown_fields`, normalización, validación (refs, tamaños, `manual`), `planHash`. Sin DB. Tests unitarios (manifiestos válidos, campos desconocidos, refs duplicadas, secretos, límites).
2. [ ] **`feature/migration-planner`** — planificador puro `plan(db, root, department, manifest) -> Vec<ProposedChange> + manual + resumen`: reutilización (4.2), `baseHash` calculado por la app, orden, dependencias. Tests con una base `database()` como los de `config_kinds.rs`.
3. [ ] **`feature/migration-preview-tool`** — tool `migration_preview` (solo lectura) en `inbound-mcp/server.rs` + frases en `explain`. Tests de tool list por token (`tool_names_for_tests`).
4. [ ] **`feature/migration-batch-core`** — cambios en `config_batch.rs`: `source="migration"`, constantes propias de límites, política de origen (sustituye `user_asked: bool` por enum), bypass del switch para ese origen, nuevo kind `coordinator.set`, claim atómico `applying_at`, diario `applied=2`, recuperador de arranque, convergencia de `agent.create`/`skill.create`. Tests: concurrencia (dos apply), crash simulado a mitad, reintento convergente, Undo.
5. [ ] **`feature/migration-submit`** — tabla `migration_runs`, `migration_submit`, `migration_status`, bandera `migration` y límites por token (UI de tokens en `InboundSettings.tsx`). Tests de idempotencia (6 casos de 5.2).
6. [ ] **`feature/migration-verify`** — `migration_verify` con veredictos y `notClaimed`. Tests de drift, `user_adjusted`, manuales.
7. [ ] **`feature/migration-card`** — UI: tarjeta agrupada por agente, sección manual, estado "parcialmente aplicada" con Reintentar/Deshacer, textos en español/inglés. Test e2e (como `coordinator-skills.spec.ts`).
8. [ ] **`feature/migration-docs`** — actualizar `get_app_context.migration`/`limitations`, README y `docs/design`; ejemplo de manifiesto.
9. [ ] **Verificación en vivo**: migrar un equipo de ejemplo (3 agentes, 2 Skills, 2 etapas, 3 manuales) con Claude y con Codex vía MCP real; registrar tasa de manifiestos válidos, errores del modelo y veredictos (la regla del proyecto: el coordinador/modelo nunca se midió en vivo antes de ampliar).

---

## 10. Riesgos y pruebas necesarias

### Riesgos

| # | Riesgo | Severidad | Mitigación |
|---|---|---|---|
| R1 | Inyección de prompt desde los archivos de origen hacia instrucciones/Skills de agentes con herramientas de archivo | Alta | Datos no confiables; texto completo visible; detector + doble tick; secretos bloquean; sin auto-accept; coordinador existente intocable |
| R2 | Apply concurrente / doble clic | Media | Claim atómico (6.2) |
| R3 | Caída a mitad de Apply deja efectos parciales | Media | Diario + recuperador + estado `parcialmente aplicada` |
| R4 | Origen `migration` amplía lo que puede proponer un cliente externo (Skills, instrucciones, settings) | Media | Bandera explícita por token, sin auto-accept, máximo un pending, tope de cambios/texto, Undo |
| R5 | El manifiesto no cabe en 64 KB (`MAX_BODY`) | Media | Mensaje claro; submit por partes está descartado (rompe idempotencia). Opción: subir el límite solo para `migration_submit` o dividir por departamento (decisión D3) |
| R6 | Coste/proveedor: el modelo elige siempre el más caro | Baja | `preferred/fallback` solo sugerencias; desplegables; cuota visible (`list_providers`) |
| R7 | Afirmar "migración completa" sin evidencia | Media | `verdict` honesto, `notClaimed` fijo, texto de la tool |
| R8 | Inconsistencia detectada: `propose_set_instructions` podría apuntar al coordinador (`visible_agent` no lo excluye) | Media | Verificar y corregir aparte del diseño |
| R9 | Colisión de nombres con agentes del usuario no relacionados | Media | `onExisting` explícito; por defecto `keep`; nunca se sobreescribe sin `baseHash` de la app |
| R10 | Subida de versión de esquema afecta a builds antiguas | Baja | Solo tablas/columnas guardadas (patrón existente) |

### Pruebas necesarias

- **Unitarias (Rust)**: parser y `deny_unknown_fields`; planificador (crear/reutilizar/actualizar/no-op; coordinador intocable; refs); `planHash` estable; detector sobre `manual` y cuerpos; límites propios.
- **Idempotencia**: los 6 casos de 5.2, incluida carrera de dos `submit` con la misma clave.
- **Fallos**: executor que falla en la posición k (rollback completo), rollback incompleto, crash simulado tras k efectos (recuperador), reintento convergente, Undo tras parcial.
- **Concurrencia**: dos `apply_checked_in` en conexiones distintas (uno gana), Apply con flow arrancando, stale por edición manual, dos tokens al mismo departamento.
- **Permisos**: token sin bandera, token tasks-only, token de un departamento apuntando a otro, auto-accept rechazado, que ninguna tool nueva pueda aplicar/deshacer, que `tools/list` por token coincida con el contrato.
- **Verificación**: veredictos `complete`, `complete_with_manual_items`, `drifted`, `user_adjusted`, `not_applied`.
- **UI/e2e (Playwright)**: tarjeta agrupada, segundo tick, desplegables, estado parcial, Undo.
- **En vivo (manual, con Claude y Codex)**: manifiesto real extraído de una carpeta de agentes; medir validez, errores y si el modelo respeta "no afirmar completo".

---

## 11. Decisiones que solo el usuario puede tomar

- **D1 — Puerta de activación**: ¿la migración exige el switch `config_writes` (y por tanto coordinador previo) o usa bandera por token + Apply del usuario? Recomendación: bandera por token + Apply (resuelve el departamento vacío).
- **D2 — Coordinador**: ¿la migración puede asignar coordinador y escribir sus instrucciones al crearlo (regla "el coordinador nunca se modifica a sí mismo")? Recomendación: sí solo al crearlo, nunca editar uno existente.
- **D3 — Tamaño**: tope de cambios/texto para migraciones (propuesta 40 / 120.000) frente a mantener 10 / 40.000 y migrar por olas (requeriría relajar "un pending por departamento").
- **D4 — Skills de departamento**: ¿incluir `skill.create` de departamento en el manifiesto (afecta a todos los agentes) o solo Skills de agente?
- **D5 — Auto-accept**: confirmar que tokens con auto-accept NO pueden usar `migration_submit`.
- **D6 — Alcance de la primera entrega**: **DECIDIDO por el usuario (2026-12-19): contrato completo, construido en pasos** (agentes, proveedores, instrucciones, Skills de texto, coordinador, etapas y pendientes manuales; cada paso en su PR, ver checklist y 12.5). D1 a D5 siguen abiertas; mis recomendaciones: D1 bandera por token + clic de Apply sin exigir `config_writes`; D2 coordinador solo al crearlo; D3 40 cambios / 120.000 caracteres; D4 solo Skills de agente en la primera entrega; D5 auto-accept excluido.

---

## 12. Condiciones de confiabilidad (revisión 2026-12-19, a petición del usuario)

Cuatro riesgos que se resuelven en el diseño ANTES de programar. Esta sección tiene prioridad sobre lo que diga el resto del documento si hay contradicción (en particular 3.3, 5, 6.1 y R5).

### 12.1 Idempotencia: "la respuesta se perdió, Claude reintenta"

Escenario: Claude envía la migración de 3 agentes; Sheansuke la guarda; la respuesta se pierde; Claude reintenta.

**Contrato.** Toda tool que escribe (`migration_begin`, `migration_put_part`, `migration_commit`, `migration_submit`) lleva `idempotencyKey` (UUID del llamador, estable durante toda la migración). La app guarda `(token_id, idempotency_key)` UNIQUE en `migration_runs` junto con `plan_hash`. Regla única: **mismo token + misma clave + mismo contenido = misma respuesta de la primera vez, sin efectos nuevos.**

| Reintento | Respuesta |
|---|---|
| Misma clave, mismo `plan_hash`, run `pending` | Devuelve `{migrationId, batchId, status:"pending"}` idénticos a los originales |
| Misma clave, run ya `applied` / `dismissed` / `partially_applied` | Devuelve ese estado (nunca crea otro batch ni vuelve a proponer tras un "no") |
| Misma clave, contenido distinto | `migration.keyReused` |
| Clave nueva, mismo contenido, el equipo ya coincide | `migration.nothingToDo` (preview `wouldBeNoop`) |
| Clave nueva mientras hay un pending propio | `config.pending` + `migrationId` vigente |
| Dos reintentos simultáneos | El segundo `INSERT` viola el UNIQUE y se resuelve leyendo la fila existente (sin segunda escritura) |

Detalles:
- La clave tiene vida de **30 días** (luego se purga con el resto de `migration_runs`), para que un reintento tardío siga siendo seguro.
- El `idempotencyKey` es obligatorio; sin él `migration_submit` falla con `migration.keyRequired` (el modelo no puede "olvidarlo").
- La respuesta es determinista: se guarda `response_json` de la primera vez y se reenvía tal cual.
- Segunda red de seguridad (convergencia, 5.1.2): aunque la clave se perdiera, un `submit` con otra clave sobre un equipo ya migrado sale como `nothingToDo` y no duplica agentes, porque el planificador compara por nombre (`agent_handle`) y por hash.

**Tests**: (a) submit → "perder" respuesta → submit idéntico: 1 batch, mismo `migrationId`; (b) 20 submits concurrentes con la misma clave: 1 batch; (c) misma clave, un carácter distinto en una instrucción: `keyReused`; (d) reintento tras Apply: estado `applied`, 0 filas nuevas; (e) reintento tras Dismiss: `dismissed`, sin batch nuevo; (f) clave nueva tras Apply completo: `nothingToDo`; (g) respuesta guardada idéntica byte a byte.

### 12.2 Tamaño: el JSON puede superar los 64 KiB

Hechos (código): `MAX_BODY = 64 * 1024` en `inbound-mcp/server.rs`, aplicado también con `DefaultBodyLimit`; el límite protege un servidor local sin streaming. Un `body` de Skill de 12.000 caracteres puede ocupar hasta ~48 KB en UTF-8 (4 bytes/carácter en el peor caso) y las instrucciones de 8.000 caracteres hasta ~32 KB; con escapes JSON, un solo agente con una Skill grande ya puede rondar los 64 KB. Un equipo de 5 agentes con 2 Skills cada uno pasa de los 64 KB con holgura.

**Decisión de diseño: no subir `MAX_BODY` global; subida por partes ("staging") dentro del límite actual.**

Tools (todas del mismo token, escritura idempotente por índice):
1. `migration_begin {idempotencyKey, schema, source, department, totalParts, totalBytes, totalSha256}`: abre una sesión de staging. Valida topes ANTES de recibir nada (`migration.tooBig` si `totalBytes` > 512 KiB o `totalParts` > 40). Devuelve `{migrationId, maxPartBytes: 48000, expiresAt}`.
2. `migration_put_part {migrationId, index, sha256, part}`: cada parte es un JSON con **elementos completos** (nunca se parte un agente ni una Skill por la mitad): `{agents:[...]}`, `{flow:{...}}`, `{manual:[...]}`. Una parte ≤ 48.000 bytes de cuerpo útil (deja margen a los 64 KiB con el sobre JSON-RPC). Reenviar el mismo `index` con el mismo `sha256` es no-op; con otro hash → `migration.partConflict`.
3. `migration_commit {migrationId}`: comprueba que están todas las partes, el `totalSha256`, ensambla el manifiesto, valida (3.1), calcula `planHash` y hace lo de `migration_submit` (12.1). Si falta una parte devuelve `{missing:[2,5]}` para que el modelo reenvíe solo esas.
   - Las migraciones pequeñas siguen usando `migration_submit` (un solo envío); es un atajo equivalente a begin + 1 parte + commit.
4. `migration_preview` acepta lo mismo: `manifest` directo si cabe, o `migrationId` de una sesión ya subida.

Almacenamiento y seguridad del staging:
- Tabla `migration_parts(migration_id, idx, sha256, body, created_at)`; **no son config ni se ejecutan**; se borran al `commit`, al `dismiss` o a la hora (TTL 1 h por sesión sin commit, 24 h tras rechazo para auditoría de conteos).
- Topes por token: 1 sesión de staging abierta, 512 KiB totales, 40 partes, 5 sesiones por hora (se suma al `calls_per_min`). Así subir por partes no es un canal para llenar el disco.
- El tamaño real se cuenta en bytes UTF-8 tras decodificar; los límites de contenido (8.000 / 12.000 / 1.024 caracteres, `MAX_MIGRATION_CHANGES`, `MAX_MIGRATION_TEXT`) siguen aplicando al ensamblado, no a cada parte.
- Si el equipo no cabe ni así (> 512 KiB o > 40 cambios): error claro `migration.tooBig` que dice cuánto sobra y propone dividir por **departamento** (cada departamento = su propia migración), nunca recortar texto en silencio.

Alternativas descartadas: subir `MAX_BODY` (agranda superficie de DoS local para todo el servidor); referencias a archivos locales (rompe la regla "sin rutas" y el aislamiento de carpetas); comprimir (no ayuda al modelo, que debe emitir JSON).

**Tests**: manifiesto de 300 KiB en 8 partes → commit OK; parte de 70 KB → rechazada por `MAX_BODY` (413); parte repetida (mismo hash) → no-op; parte repetida con otro hash → `partConflict`; commit con parte ausente → `missing`; hash total erróneo → `migration.hashMismatch`; sesión caducada tras 1 h; límite de 512 KiB; carácter de 4 bytes en cada posición de borde (el conteo es en bytes); partes llegando desordenadas.

### 12.3 Departamento nuevo: "migra Content Lab" sin duplicarlo

Problema (código): un batch pertenece a un departamento (`config_batches.department_id` con FK y un único pending por departamento); un departamento que no existe no puede ser dueño del batch. `create_department` del MCP existe, pero solo para tokens `All`, es directo y no es idempotente (`chat_storage::create_department_in` por nombre; no verifiqué cómo trata duplicados).

**Propuesta.** El departamento nuevo forma parte de la sesión de migración, no de una llamada suelta:

- `migration_begin` (o `migration_submit`) admite `department: {id}` **o** `department: {create: {name}}`.
- Con `create`, la app crea el departamento VACÍO en `migration_begin`/`commit` (el mismo efecto inocuo que ya existe hoy con `create_department`: sin agentes, carpetas, Skills ni instrucciones) y lo registra en la propia fila de `migration_runs` (`department_id`, `department_created=1`). Es una operación **dentro de la idempotencia de la clave**: un reintento devuelve el mismo `departmentId`, nunca otro.
- Reglas anti-duplicado:
  1. Si ya hay un departamento con ese nombre (comparación por el mismo normalizador que usa la app) y NO lo creó esta misma clave → `migration.departmentExists {id}`; el modelo debe decidir y volver a enviar con `department:{id}` (reutilizar). **Nunca se fusiona ni se reutiliza en silencio.**
  2. Reutilizar un departamento existente exige que el token tenga alcance sobre él (token de un departamento: solo el suyo).
  3. Crear exige token `All` (como hoy) y respeta `MAX_OUTSIDE_DEPARTMENTS` y el cooldown/burst del token (`check_creation_in`/`record_creation_in`).
  4. El departamento queda marcado "creado por migración mig_…" (tabla `inbound_created` ya existente) y la tarjeta lo muestra.
- Si el usuario rechaza la migración, el departamento vacío queda (como queda hoy tras un `create_department`): se ve etiquetado y el usuario puede borrarlo en la app; la tarjeta de rechazo ofrece el enlace. No hay borrado automático (regla del proyecto: nada borra solo).
- Orden seguro dentro del run: 1) resolver/crear departamento (idempotente), 2) staging de partes, 3) commit → batch `pending`. Si algo falla antes del commit, la sesión caduca y el departamento vacío se reutiliza en el reintento con la misma clave.
- Alternativa considerada: crear el departamento al hacer Apply (como un cambio más del batch). Descartada: el batch necesita un `department_id` válido desde la propuesta (FK, índice de pending, notificación, tarjeta) y habría que partir el modelo de datos.

**Tests**: crear + reintento con la misma clave → 1 departamento; mismo nombre con otra clave → `departmentExists`; token de un departamento con `create` → `migration.departmentNotAllowed`; reutilizar `department:{id}` de otro token → error de alcance; tope de departamentos creados; crash entre crear departamento y commit → el reintento reutiliza el departamento ya creado; rechazo → el departamento vacío sigue, etiquetado.

### 12.4 Atomicidad: la app se cierra a mitad de Apply

Escenario: Apply crea 3 agentes, guarda 2 Skills y la app se cierra antes del `flow.layout`.

Estado actual (verificado): `apply_checked_in` aplica todos los executors y SOLO al final, en una transacción corta, escribe `config_changes.applied/before/after/undo` y `status='applied'`. Si el proceso muere antes, no queda constancia de nada y el batch sigue `pending` con efectos parciales: el reintento choca con `nameTaken`/`skillExists` y Undo no sabe qué deshacer.

**Propuesta: diario previo (write-ahead) + recuperación explícita.**

1. **Tabla de diario** `config_journal(batch_id, step_idx, kind, phase, undo_json, before_json, after_hash, ts)` con `phase ∈ planned | started | done | compensated | failed`.
   - Antes de ejecutar un executor: se confirma en SQLite (commit propio) una fila `started` con el `undo` PRECALCULADO que ese executor pueda derivar (ids o nombres determinados de antemano: p. ej. el `agentId` se genera antes y se guarda; la ruta de la carpeta de la Skill es determinista por agente+nombre).
   - Tras ejecutar: `done` + `after_hash`, en otro commit.
   - El diario se escribe en la conexión de la app, no dentro de la transacción del executor, para que sobreviva a un cierre.
2. **Estados de la migración** (`migration_runs.status` y `config_batches` vía columna guardada `applying_at`, sin tocar el `CHECK`):
   `pending → applying → applied` (camino feliz) y `applying → partially_applied` (recuperada tras cierre/fallo) → `rolled_back` (si se deshace) o `applied` (si se completa).
   Más `failed` (error con rollback completo: el batch vuelve a `pending`, sin efectos).
3. **Claim atómico** al empezar: `UPDATE ... SET applying_at=now WHERE id=? AND status='pending' AND applying_at IS NULL`; si no cambia ninguna fila, `config.alreadyApplying` (cierra también el doble Apply, 6.2).
4. **Recuperador** (al arrancar la app y al abrir la tarjeta; nunca continúa solo):
   - lee batches con `applying_at` y sin `applied_at`;
   - por cada fila `started` sin `done` comprueba con el `state_hash` del executor si el efecto existe y coincide con lo esperado → la marca `done` (el cierre ocurrió justo después del efecto); si no existe → `planned` (nunca ocurrió); si existe pero distinto → `failed` + conflicto visible;
   - si todo está `done` → solo faltaba el `UPDATE status`: completa el registro y pasa a `applied`;
   - si no → estado `partially_applied`, que bloquea el departamento como un flow sin terminar (`flow.locked` y arranque de flows rechazado) hasta que el usuario decida.
5. **Qué ve y puede hacer el usuario** (solo clics): tarjeta "Migración interrumpida: 3 agentes y 2 Skills aplicados, falta el flujo".
   - **Reanudar**: re-ejecuta SOLO lo pendiente, con executors convergentes (5.1.2: un ítem que ya coincide es no-op, uno que difiere es conflicto y se detiene). Mismo orden fijo y mismas guardas `stale`.
   - **Deshacer lo aplicado**: ejecuta el `undo` guardado de los pasos `done` en orden inverso (agentes → papelera restaurable, Skills → papelera de Skills, layout anterior). **Undo seguro**: antes de cada paso se compara `after_hash` con el estado actual; si el usuario cambió algo después, ese paso se omite y se lista ("No deshecho: Writer, cambiado después"). Nunca sobrescribe ni borra definitivamente.
   - **Dejar como está**: acepta el estado parcial (queda registrado como `partially_applied` + aceptado).
6. **Reintento del llamador**: `migration_status` devuelve `partially_applied` con la lista por ítem; el cliente MCP NO puede reanudar ni deshacer (solo el usuario). El `migration_verify` marca `incomplete`.
7. **Orden de pasos pensado para minimizar daño parcial**: agentes (inactivos, inofensivos) → instrucciones/ajustes → Skills → coordinador → `flow.layout` al final. Un corte antes del layout deja agentes sin turno en el flujo, nunca un flujo apuntando a algo inexistente.
8. **Cierre limpio**: la app (ya con ejecución en segundo plano y confirmación al salir) avisa si hay un `applying` en curso y espera a que termine el paso actual; el cierre brusco (kill) es el caso que cubre el diario.

**Tests** (inyección de fallos, parametrizados por cada punto de corte):
- Hook de pruebas `crash_after(step, phase)` que aborta el proceso simulado entre `started`/`done` de cada paso para N=1..K y verifica: tras "reiniciar" (reabrir DB + recuperador) el estado reportado es exacto (`done` vs `planned` vs `failed`), 0 duplicados al **Reanudar**, y 0 pérdidas al **Deshacer**.
- Corte entre el último `done` y el `UPDATE status` → pasa a `applied` sin reaplicar nada.
- Executor que falla en el paso k → rollback en orden inverso; rollback que también falla → `partially_applied` (no `pending`).
- Usuario edita un agente tras un corte → Deshacer lo omite y lo informa; Reanudar lo marca conflicto.
- Dos Apply a la vez → uno `alreadyApplying`.
- Flow bloqueado mientras `partially_applied`; se libera tras Reanudar/Deshacer/Dejar.
- Archivos de Skill: corte tras escribir `SKILL.md` y antes de registrar `done` → recuperador reconoce por hash.

### 12.5 Cambios al contrato y al checklist por esta sección

- Tools nuevas: `migration_begin`, `migration_put_part`, `migration_commit` (además de preview/submit/status/verify). `migration_submit` queda como atajo de un solo envío.
- `migration_runs` gana `department_id`, `department_created`, `response_json`, `status`, `expires_at`; tablas nuevas `migration_parts` y `config_journal`.
- Estados visibles al llamador: `staging`, `pending`, `applying`, `applied`, `partially_applied`, `rolled_back`, `failed`, `dismissed`, `stale`, `expired`.
- Checklist: el paso 4 (`feature/migration-batch-core`) se divide en 4a (claim + diario + recuperador + estados) y 4b (límites/origen/kinds); se añade `feature/migration-staging` (begin/put_part/commit + TTL + topes) antes del paso 5; el paso 5 incluye la resolución/creación idempotente del departamento. Los 4 bloques de pruebas anteriores son criterio de aceptación de cada PR.
- Orden recomendado de construcción por riesgo: **4a (atomicidad) → idempotencia (5) → staging → departamento nuevo → UI**. La atomicidad va primero porque cambia el motor compartido con el coordinador y es lo que más cuesta corregir después.

---

## 13. Revisión bajo el alcance "migración completa desde cero" (2026-12-19, 2ª revisión)

Nuevo requisito del usuario: la primera entrega debe llevar un flujo de origen hasta un **departamento operativo**, incluido el departamento nuevo, el coordinador con instrucciones, agentes nuevos o reutilizados, Skills de texto con fundamento, etapas secuenciales/paralelas, vista previa completa, aplicar y verificar con reintentos seguros. **Esta sección prevalece sobre 1–12 donde haya contradicción** (en concreto: 12.3 se rehace, D1/D2/D6 cambian, y el checklist de la sección 9 se sustituye por el de 13.9). Solo diseño.

### 13.1 Quién hace qué (reparto de responsabilidades)

Sheansuke NO puede leer el origen (otra herramienta, otras carpetas, otros permisos); lo dice ya `get_app_context.limitations`. Por tanto:

| Paso del usuario | Quién | Cómo |
|---|---|---|
| 1. Leer el flujo de origen | Claude/Codex, con SUS herramientas y accesos autorizados | Fuera de Sheansuke. Sheansuke no recibe rutas ni abre nada del origen |
| 2. Interpretar objetivo, roles, dependencias | Claude/Codex | Guiados por `migration_guide` (13.3) y el esquema del manifiesto |
| 3. Proponer/crear departamento | Sheansuke (a petición del manifiesto) | 13.4 |
| 4. Coordinador | Sheansuke aplica lo que el manifiesto propone, tras Apply | 13.5 |
| 5–8. Agentes, instrucciones, Skills, etapas | Sheansuke aplica; el modelo propone | Manifiesto + planificador (4.2) |
| 9. Vista previa completa | Sheansuke | `migration_preview` + tarjeta |
| 10. Aplicar y verificar | Usuario aplica; Sheansuke verifica | 12.4 + 13.8 |

Consecuencia honesta: **la app no puede comprobar que lo que el modelo dice del origen sea cierto.** Lo que sí puede es (a) obligar a que cada instrucción y cada Skill declare de dónde sale, (b) mostrar esa procedencia al usuario junto al texto, (c) bloquear lo que no declare fundamento, y (d) listar lo que falta. La verificación de verdad la hace el usuario al leer la tarjeta.

### 13.2 Manifiesto v2 (`sheansuke.migration/2`): fundamento, huecos y supuestos

Se mantiene lo de 3.1 y se añade (campos nuevos en negrita):

```json
{
  "schema": "sheansuke.migration/2",
  "idempotencyKey": "…",
  "source": { "tool": "claude-code", "label": "Pipeline de contenido semanal", "fingerprint": "sha256:…" },
  "objective": "Producir y revisar un boletín semanal a partir de noticias del sector.",
  "department": { "create": { "name": "Content Lab" } },
  "coordinator": {
    "name": "Lead",
    "provider": { "preferred": "claude", "fallback": ["codex"] },
    "instructions": "Planificas el boletín semanal: ...",
    "evidence": [{ "ref": "README.md#flujo", "quote": "El director reparte las secciones…" }]
  },
  "agents": [
    {
      "ref": "writer", "name": "Writer",
      "responsibility": "Redacta las secciones del boletín.",
      "inputs": ["lista de noticias"], "outputs": ["borrador de sección"],
      "provider": { "preferred": "claude", "fallback": [] },
      "instructions": "…",
      "evidence": [{ "ref": "agents/writer.md", "quote": "Escribes con tono cercano…" }],
      "skills": [{
        "name": "newsletter-tone", "description": "Tono y estructura del boletín.", "body": "…",
        "evidence": [{ "ref": "style-guide.md#tono", "quote": "…" }]
      }],
      "reuse": { "match": "name", "onExisting": "keep" }
    }
  ],
  "flow": { "stages": [["researcher"], ["writer", "designer"], ["reviewer"]], "evidence": [{ "ref": "README.md#orden", "quote": "…" }] },
  "gaps": [
    { "about": "reviewer", "what": "El origen no dice qué criterios usa el revisor.", "severity": "blocking" }
  ],
  "assumptions": [
    { "about": "designer", "what": "Se asume que trabaja en paralelo con Writer porque ambos solo dependen de la investigación." }
  ],
  "manual": [
    { "agentRef": "writer", "kind": "folders", "blocking": false, "note": "…" }
  ]
}
```

Reglas (las comprueba la app, no el prompt):
- **`evidence[]`** (≤ 3 entradas, `ref` ≤ 120 chars, `quote` ≤ 300 chars): `ref` es una ETIQUETA mostrada como texto plano; la app nunca la abre ni la interpreta. Si `ref` o `quote` parecen una ruta de credenciales (`.env`, `id_rsa`, `auth.json`…) pasan por `scan_text` y se rechaza el manifiesto.
- **Skill sin `evidence` → rechazada** (`migration.skillWithoutEvidence`): es la regla "no inventar Skills que el origen no permita fundamentar". **Instrucciones de agente/coordinador sin `evidence`** → se aceptan pero la fila sale marcada "Inferido, sin fuente" y requiere el segundo tick de confirmación (misma mecánica que `flags`). Decisión D10: ¿rechazar también estas?
- **`gaps[]`**: información que falta. `severity: "blocking"` impide marcar la migración como `complete` en `verify` y se muestra arriba de la tarjeta; el usuario puede aplicar igualmente (es su decisión) pero el veredicto será `complete_with_gaps`.
- **`assumptions[]`**: inferencias del modelo (p. ej. paralelismo) visibles en la tarjeta, junto a la fila afectada.
- **`manual[].blocking`**: indica si el departamento no es operativo sin ese paso (p. ej. una carpeta de trabajo imprescindible).
- **`responsibility`, `inputs`, `outputs`** por agente: alimentan los avisos de diseño (13.3) y se muestran en la tarjeta; no se escriben en el agente.
- **`source.fingerprint`** (hash del origen que calcula el modelo): permite avisar "ya migraste este origen en el departamento X" sin que Sheansuke lo lea.
- Skills solo de agente en la primera entrega (D4); Skills de departamento fuera.

### 13.3 Criterio de diseño: cuántos agentes, Skills y qué evitar

Dos mecanismos complementarios:

1. **`migration_guide`** (nueva tool de solo lectura, texto estático versionado, como `get_app_context`): reglas para el modelo ANTES de interpretar el origen. Contenido propuesto:
   - Un agente por responsabilidad con entradas/salidas y herramientas o modelo distintos; no uno por "título de puesto".
   - Si una capacidad es reutilizable (un estilo, un formato, un checklist) y no justifica un turno propio en el flujo, **es una Skill del agente que la usa**, no otro agente.
   - No crear agentes "gestor", "supervisor" ni "documentador" si el origen no los tiene; el coordinador ya planifica.
   - Crear Skills solo con texto fuente suficiente; si falta, declararlo en `gaps`.
   - Marcar como `assumption` todo lo inferido; no inventar instrucciones.
   - Paralelo solo si no hay dependencia de salida a entrada entre los agentes; en la duda, secuencial y anotarlo como `assumption`.
2. **Avisos de diseño en la app** (`design_warnings`, en `migration_preview` y en la tarjeta; son avisos, nunca bloquean): más de 6 agentes de trabajo (umbral editable; D12); dos agentes con `responsibility`/instrucciones casi idénticas (similitud simple de texto, reutilizando si procede el detector de redundancia del coordinador, PR 45 `advice.rs`, que no leí en este diseño); agente sin `outputs` ni consumidor posterior en las etapas; agente con instrucciones < 40 caracteres; etapa paralela con agentes cuyo `inputs` incluye el `outputs` del otro; coordinador listado también como agente de trabajo; todos los agentes en un mismo proveedor (aviso ya existente en `create_agent`).

Honestidad: estos avisos son heurísticos; no sustituyen la lectura del usuario y su calidad no está medida (hay que medirla en el paso de verificación en vivo, 13.9 PR 10).

### 13.4 Departamento nuevo: crear sin duplicar y qué pasa si el usuario cancela (rehace 12.3)

Cambio de fondo respecto a 12.3: **el departamento se crea en el `commit`, no en el `begin`**, para que una subida abortada no deje nada. Las partes del staging pertenecen a la ejecución (`migration_runs`), no al departamento.

**Flujo seguro:**
1. `migration_preview {department:{create:{name}}}` planifica contra un **departamento virtual vacío**: no escribe nada. Muestra `departmentWouldBeCreated: true` y, si ya hay un departamento con ese nombre normalizado, `departmentExists: {id}` con aviso.
2. `migration_commit`/`submit` con la misma clave: en una sola transacción SQLite (a) revisa duplicado por nombre normalizado y por `source.fingerprint`, (b) crea el departamento vacío, (c) guarda el batch `pending` y la fila de `migration_runs` con `department_id` y `department_created=1`. O todo o nada: no existe el estado "departamento creado pero sin batch".
3. Reintento con la misma clave: devuelve el mismo `departmentId` y `migrationId`. Con clave distinta y mismo nombre: `migration.departmentExists`; el modelo debe pedir confirmación al usuario y reenviar `department:{id}` (reutilizar). **Nunca se fusiona ni se reutiliza en silencio.**
4. Requisitos del token: alcance `All`, `Config::Write` y bandera `migration`; respeta `MAX_OUTSIDE_DEPARTMENTS`, cooldown y burst (`check_creation_in`/`record_creation_in`).

**Estado del departamento mientras la migración está pendiente** (decisión D7/D8):
- **Opción A (recomendada para la 1.ª entrega): visible y etiquetado** "Migración pendiente de revisión (mig_…)". Es vacío (sin agentes, Skills ni carpetas del usuario), no hay que tocar ninguna consulta de listados, y el usuario ve qué existe.
- **Opción B: oculto** hasta Apply (columna guardada `departments.provisional_run` y filtro en cada listado, notificaciones, dashboard y selectores; no cuantifiqué cuántas consultas hay, es riesgo de olvidar una).
- Importante: `finish_department_created` (carpeta del departamento en `%USERPROFILE%\.sheansukeagents\`, chats por defecto) se ejecuta hoy al crear. Hay que verificar si se puede diferir al Apply para que una migración cancelada no deje carpetas en disco; si no, se documenta que existe una carpeta vacía.

**Qué pasa si el usuario cancela:**

| Acción | Resultado |
|---|---|
| **Rechazar** (Dismiss) la tarjeta | Run `dismissed`; el batch no escribe nada. El departamento vacío queda etiquetado "Migración rechazada"; la tarjeta ofrece **"Descartar departamento vacío"** (acción del usuario) si el departamento sigue intacto (sin agentes, chats con mensajes, carpetas asignadas ni Skills; se comprueba por hash). Si el usuario lo usa, el departamento se elimina; si algo cambió, el botón desaparece y el departamento se conserva |
| Ignorar y no decidir | El batch caduca (TTL 7 días, nuevo; hoy los batches no caducan salvo por `stale`): run `expired`, mismo tratamiento que Dismiss. Nada se borra solo |
| Cerrar la app | Nada se pierde: todo está en SQLite; al volver, la tarjeta sigue pendiente |
| Reintento del llamador tras rechazo, misma clave | Devuelve `dismissed`, no reabre (evita insistir tras un "no"); clave nueva = nueva propuesta, que reutiliza el departamento vacío si sigue intacto y es el mismo nombre/fingerprint |
| Apply falla y se revierte por completo | El batch vuelve a `pending`, el departamento sigue vacío; el reintento es seguro |
| Apply interrumpido (parcial) | 12.4: `partially_applied`, el departamento queda **visible** y bloqueado para flujos hasta que el usuario elija Reanudar/Deshacer/Dejar |
| Deshacer tras un Apply completo | Los agentes van a la papelera restaurable; el departamento **no** se borra (ya fue usado); queda vacío y etiquetado, con el mismo botón "Descartar" |

Prerrequisito a verificar: **no comprobé que exista hoy una acción de borrado de departamento** (sí existe la de agentes, fase E, con papelera). Si no existe, "Descartar departamento vacío" es trabajo nuevo (PR 6) o, en su defecto, el departamento vacío queda y el usuario lo gestiona; el diseño funciona en ambos casos. Decisión D7.

### 13.5 Coordinador

- Se crea como un `agent.create` con `role: coordinator` en el manifiesto y un kind nuevo `coordinator.set` posterior (ya previsto en 2.2): asigna el agente al departamento como coordinador y enciende la planificación (`plan_store::set_coordinator_in` + `set_enabled_in`, lo mismo que hace la rama `"coordinator"` de `inbound_config.rs::apply_kind`). El coordinador no ocupa turno de flujo (el agente nuevo "pierde" su turno, regla ya existente del inbound).
- **Proveedor del coordinador**: solo `claude`, `codex` o `antigravity` (comprobación ya existente `coordinator_provider`); si el preferido no está disponible, `problems` bloquea Apply como en `agent.create`.
- **Instrucciones del coordinador**: las propone el modelo con fundamento (`evidence`) y se muestran completas. Regla de proyecto "el coordinador nunca se modifica a sí mismo": aquí no se viola (el coordinador no actúa); pero **un coordinador ya existente en un departamento reutilizado NO se edita ni se reemplaza**: la fila sale como `agent.reuse` + aviso "ya tiene coordinador; la migración no lo cambia" y los agentes se crean igualmente. Reemplazar un coordinador existente queda fuera (D2).
- **Sin `config_writes`**: un departamento nuevo no tiene coordinador, así que `config_writes_in` (que lo exige) no puede estar encendido. Por eso la puerta de la migración es la bandera del token + el clic de Apply (D1, ahora necesaria y no solo recomendada). La bandera NO enciende `config_writes` ni tiene ningún otro efecto después del Apply: tras aplicarse, el coordinador es normal y el usuario decide si activa `config_writes`.

### 13.6 Reutilizar sin sobrescribir en silencio

Sustituye y endurece 4.2:
- Por defecto `onExisting: keep`. Para tocar un agente o una Skill existentes el manifiesto debe pedirlo (`update_instructions`, `update_skill`) **y** la fila aparece en la tarjeta con diff, **sin marcar por defecto** (el usuario la activa). Esto es lo contrario del comportamiento de las filas nuevas, que vienen marcadas.
- `baseHash` SIEMPRE lo calcula la app al preview/submit; si el agente cambió entre preview y Apply → `stale` (ya existe).
- Conflicto real (existe con contenido distinto y el manifiesto no pidió actualizar): fila informativa "Conflicto: existe `Writer` con otras instrucciones; se conserva el tuyo", visible, sin acción.
- Reutilizar un agente del departamento no cambia su proveedor/modelo/effort/Skills salvo fila explícita; las Skills nuevas se añaden a un agente reutilizado solo si el manifiesto las propone y tienen `evidence`.
- Nada se reutiliza entre departamentos; un agente de otro departamento con el mismo nombre se menciona como aviso, no se mueve (no se usa `propose_move_agent`).

### 13.7 Permisos mínimos (resumen para esta entrega)

- Token nuevo (o existente) con: alcance `All` **solo si el manifiesto crea el departamento** (si el departamento ya existe, basta alcance de ese departamento), `Config::Write`, bandera `migration` y límites de ritmo. Sin bandera, las tools `migration_*` ni aparecen en `tools/list`.
- Sin acceso a carpetas, guardrails, permisos de archivos, servidores MCP/secretos, switches, borrado, tokens, arrancar flujos. Auto-accept no puede enviar migraciones (D5).
- Todo texto del manifiesto es dato no confiable (detector, doble tick, bloqueo de secretos, texto completo visible).
- `evidence.ref` es etiqueta, nunca ruta que la app abra.

### 13.8 Aplicar y verificar: "departamento operativo"

`migration_verify` (12.5) añade una **comprobación de operatividad** (`readiness`), calculada por la app sobre el estado real:

| Criterio | Cómo se comprueba |
|---|---|
| Departamento existe y es el esperado | `department_id` de la run |
| Coordinador asignado y planificación activada | `plan_store::coordinator_in` + `coordinator_enabled_in` |
| ≥ 1 agente activo en el flujo y etapas = las del manifiesto (o ajustadas por el usuario) | `flow_store::active_in` |
| Cada agente tiene proveedor habilitado y modelo disponible | `setup_problems` sobre el estado real |
| Instrucciones y Skills coinciden por hash (o `user_adjusted`) | hashes de 12/3.5 |
| Sin `manual[].blocking` pendientes y sin `gaps` bloqueantes | manifiesto + estado |

Veredictos: `operational` (todo OK), `operational_with_manual_items`, `operational_with_gaps`, `not_operational` (con la lista de lo que falta), `drifted`, `incomplete`, `not_applied`. **Nunca `operational` si queda un criterio sin cumplir ni si el estado es `partially_applied`.**
Comprobación funcional opcional, solo a petición del usuario: una ejecución de prueba del flujo en el modo **simulado** que ya existe (los flujos tienen modo `simulated`, visto en `flows.mode`; **no verifiqué cómo se dispara desde la UI**). La app NUNCA la arranca sola.

### 13.9 Decisiones pendientes (revisadas)

| # | Decisión | Recomendación |
|---|---|---|
| D1 | Puerta: bandera por token + Apply, sin exigir `config_writes` | **Ahora imprescindible** (departamento nuevo sin coordinador). Confirmar |
| D2 | Coordinador: se crea con instrucciones en la migración; uno existente no se reemplaza | Sí a ambas partes |
| D3 | Topes de migración | 40 cambios / 120.000 caracteres / 512 KiB subidos; un equipo de 8 agentes con 1 Skill cada uno ≈ 1+8+8+3 = 20 cambios |
| D4 | Skills de departamento | Fuera de la primera entrega; solo Skills de agente |
| D5 | Auto-accept puede enviar migraciones | No |
| D6 | Alcance de la 1.ª entrega | **Decidido**: completo, por pasos; ahora además "hasta departamento operativo" |
| D7 | Cancelar: ¿botón "Descartar departamento vacío" (borrado a petición del usuario) o conservar siempre? Requiere que exista/creemos borrado de departamento | **DECIDIDO (2026-12-19): visible, etiquetado y con botón "Descartar"**, solo si sigue intacto; nada se borra solo |
| D8 | Departamento pendiente: visible etiquetado (A) u oculto (B) | **DECIDIDO: A (visible y etiquetado)** |
| D9 | Caducidad de migraciones pendientes | 7 días, sin borrado automático |
| D10 | Instrucciones sin `evidence`: aviso + segundo tick (propuesta) o rechazo | Aviso + segundo tick; Skills sin `evidence` se rechazan siempre |
| D11 | Experiencia de token: ¿el usuario crea un token "Migración" en Settings con la bandera, o la bandera se enciende al lanzar "Migrar equipo" desde la app (token de un solo uso)? | Token dedicado "Migración" en Settings (reutiliza `InboundSettings.tsx`) |
| D12 | Umbral del aviso de "demasiados agentes" | 6 trabajadores, editable |
| D13 | Prueba funcional simulada tras verificar | Ofrecerla como botón, nunca automática |

### 13.10 Cambios necesarios respecto al diseño anterior (resumen)

1. **Manifiesto v2**: `objective`, `evidence`, `gaps`, `assumptions`, `responsibility/inputs/outputs`, `department.create`, `coordinator`, `source.fingerprint`, `manual[].blocking`.
2. **Tool nueva `migration_guide`** (texto estático) y `design_warnings` en preview.
3. **12.3 rehecho**: el departamento se crea en el commit, en la misma transacción que el batch; estados y cancelación de 13.4; botón "Descartar" y caducidad.
4. **Kind `coordinator.set`** y creación del coordinador dentro del batch; D1 pasa de recomendación a requisito.
5. **Reutilización endurecida** (13.6): filas de modificación sin marcar por defecto.
6. **Verificación con `readiness`** y veredictos de operatividad (13.8).
7. Todo lo de 12 (idempotencia, staging, diario/recuperación) se mantiene.
8. `get_app_context.migration` y `limitations` se reescriben para describir este flujo y la responsabilidad del modelo de leer el origen.

### 13.11 Checklist de PRs incrementales (sustituye a la sección 9)

Cada PR: rama `feature/<nombre>` (o `docs/<nombre>`), PR a `main`, tests propios, sin push directo. Tres hitos demostrables.

**Hito M1 — "preview de punta a punta, sin escribir" (utilizable ya por Claude/Codex)**
1. [ ] `docs/migration-design` — este documento a `docs/design/migration-mcp.md` (decisiones D1–D13 resueltas).
2. [ ] `feature/migration-manifest` — tipos v2 (`deny_unknown_fields`), validación, evidencia/huecos/supuestos, `planHash`, rechazos (Skill sin evidencia, secretos). Puro, sin DB.
3. [ ] `feature/migration-planner` — planificador contra estado real o **departamento virtual vacío**: crear/reutilizar/conflicto, `baseHash` por la app, orden determinista, coordinador, etapas, `design_warnings`. Puro con base en memoria como `config_kinds.rs`.
4. [ ] `feature/migration-preview-tool` — token con bandera `migration` (Settings), tools `migration_guide` y `migration_preview` (solo lectura). **Demo M1**: Claude lee una carpeta de agentes de ejemplo y recibe un preview coherente sin tocar la app.

**Hito M2 — "aplicar de forma segura" (núcleo)**
5. [ ] `feature/config-batch-journal` — claim atómico, `config_journal`, recuperador al arrancar, estados `applying/partially_applied`, Reanudar/Deshacer/Dejar (engine + acciones; tarjeta mínima). Beneficia también al coordinador.
6. [ ] `feature/migration-batch-origin` — origen `migration` en `config_batch.rs` (topes, bypass del switch solo para ese origen, `coordinator.set`, convergencia de `agent.create`/`skill.create`, filas sin marcar para modificar existentes).
7. [ ] `feature/migration-submit-department` — `migration_runs`, `migration_submit/status`, creación del departamento en la misma transacción que el batch, anti-duplicado (nombre + fingerprint), cancelación/caducidad (TTL 7 días), etiquetado, "Descartar departamento vacío" (si hace falta, incluye el borrado de departamento vacío). **Demo M2**: migración pequeña (coordinador + 2 agentes + 1 Skill + 2 etapas) aplicada con clic, reintento seguro y recuperación tras kill.

**Hito M3 — "migración completa operativa"**
8. [x] `feature/migration-staging` — `migration_begin/put_part/commit`, TTL, topes, hashes.
9. [x] `feature/migration-verify` — `migration_verify` con `readiness` y veredictos; botón opcional de prueba simulada.
10. [ ] `feature/migration-card` — tarjeta única de migración según la sección 14 (cabecera con aviso del departamento ya existente, resumen por secciones plegables, huecos/supuestos/avisos arriba, procedencia, filas de conflicto, confirmación contextual, Apply con recuento, estado parcial, Descartar, Undo); ES/EN; e2e Playwright. Se divide en 10a (solo lectura: cabecera, secciones, procedencia, avisos) y 10b (acciones: selección con dependencias, confirmaciones, Apply/Descartar/Undo/estado parcial).
11. [ ] `feature/migration-live-check` — verificación en vivo con **Claude y Codex** migrando un flujo real de ejemplo (3–6 agentes, 2 etapas con paralelismo, 2 Skills, huecos y manuales): medir manifiestos válidos, agentes redundantes, Skills inventadas, uso de `gaps`; docs, README, reescritura de `get_app_context.migration`. **Demo final**: del flujo de origen a un departamento con veredicto `operational*`.

### 13.12 Riesgos nuevos de este alcance

| # | Riesgo | Mitigación |
|---|---|---|
| R11 | El modelo inventa roles/Skills "razonables" sin fuente | `evidence` obligatoria en Skills, marca "inferido" en instrucciones, `gaps` visibles, `migration_guide`; medición en vivo (PR 11) |
| R12 | `evidence.quote` falsa (la app no puede comprobarla) | Se muestra como atestación del modelo, no como verificación; el usuario es el control |
| R13 | Demasiados agentes / redundancia | `design_warnings`, guía, tope blando 6, filas desmarcables |
| R14 | Departamento vacío huérfano tras cancelar | Etiquetado, botón a petición, caducidad sin borrado automático |
| R15 | Carpeta de departamento creada en disco antes del Apply | Verificar diferir `finish_department_created`; si no, documentar |
| R16 | Bandera de migración mal entendida como permiso amplio | Token dedicado, sin auto-accept, sin tools de aplicar, un solo pending, topes |
| R17 | Alcance crece más que la capacidad de revisión | Hitos M1→M3 con demo en cada uno; el usuario puede detenerse en M1 con valor |

Lo que NO verifiqué en esta revisión: `advice.rs` (detector de redundancia), la existencia de borrado de departamento, el diferimiento de `finish_department_created`, el disparo de la prueba simulada desde la UI, y el número de consultas que listan departamentos. Cada uno está marcado donde afecta al diseño.

---

## 14. Tarjeta de migración (UI) y evaluación de la propuesta de UX de Codex (2026-12-19)

Propuesta de Codex (resumen): una migración = una card agrupada (departamento, coordinador, agentes, instrucciones, Skills, flujo, pendientes manuales) con `[Ver detalles] [Apply] [Descartar]`; un único Apply; selección individual opcional; validación de dependencias al desmarcar; confirmación adicional dentro de la card ante riesgo; Undo del conjunto con protección ante cambios posteriores; indicar claramente que el departamento vacío ya existe antes de Apply.

**Cobertura:** tomé el diseño por escrito y el código de `config_batch.rs`; **no leí la UI actual de la tarjeta** (no abrí `Proposals.tsx` ni los componentes de batch), así que lo que digo sobre lo que "ya hace la tarjeta" viene del motor y del diseño `coordinator-config-writes.md`, no de la pantalla.

### 14.1 Qué ya cubre el diseño (acuerdo)

| Propuesta de Codex | Estado en el diseño/código |
|---|---|
| Una migración = una card, un Apply | Ya es así: un batch pendiente por departamento y `apply_checked_in` aplica la selección completa o nada |
| Selección individual para excluir cambios | Ya existe: `selected` en `configApply`, un checkbox por cambio |
| Validación de dependencias | Motor: `selection_in` rechaza una fila marcada cuyo padre no lo está (`config.dependency`) y `references()` crea las dependencias solas. El diseño 4.5 dice que desmarcar un agente desmarca lo que depende, con aviso; **no verifiqué que la UI actual lo haga solo (en el motor es un rechazo, no un auto-desmarcado)** |
| Confirmación extra ante riesgo | Ya existe como segundo tick de filas con `flags` y bloqueo por secreto (`needsConfirmation`, `secretInText`) |
| Undo del conjunto con protección | Ya existe: `undo_in` con `after_hash` (`undoChanged`) y "Restaurar versión anterior"; más el Accept para cerrarlo |
| Descartar | `dismiss_in` (nada se escribió) |

### 14.2 Qué es nuevo y lo adopto

1. **Aviso explícito del departamento ya existente**: encabezado fijo de la card: "El departamento *Content Lab* ya existe, vacío, desde el [fecha]. Si cancelas queda así: puedes descartarlo con el botón de abajo." Coincide con D7/D8 decididas. La causa no es solo "limitación del modelo de datos": un batch necesita un `department_id` válido (FK e índice de un solo pending), y por eso se crea con el batch en una transacción (13.4).
2. **Resumen por secciones plegables** como índice de la card (departamento, coordinador, agentes, instrucciones, Skills, flujo, pendientes manuales), cada una con su recuento y marcas de estado (✔ completa, ⚠ avisos, ✋ manual). Hoy el diseño tenía "agrupar por agente"; el resumen por sección es una vista complementaria y me parece mejor punto de entrada.
3. **Recuento en el botón**: "Aplicar 12 de 15 cambios" (hace visible la selección parcial).
4. **Confirmación contextual dentro de la misma card** ampliada a casos nuevos de este alcance (ver 14.4).

### 14.3 Dónde discrepo (y por qué)

1. **"Instrucciones — Configuradas por agente" como línea resumen.** Una línea así invita a aprobar texto sin verlo. La regla de proyecto de las cards de configuración es: **el texto completo que se va a escribir se ve siempre, sin truncar** (diseño 4.4). Resumen sí, pero como cabecera plegable: una sección con filas de texto completo a un clic, y **se abren solas** las secciones/filas con `flags`, "inferido sin fuente", conflicto, `problems`, o huecos bloqueantes. Apply no exige haber abierto todo (sería fricción sin garantía), pero lo riesgoso nunca viene plegado.
2. **"Flujo — Researcher → Script Writer → Reviewer"** solo expresa una cadena. El flujo tiene etapas paralelas: mostrar `1. Researcher · 2. Script Writer + Designer (en paralelo) · 3. Reviewer` (el `describe` de `flow.layout` ya genera ese formato) y el "antes" si el departamento tenía flujo.
3. **"Puedes ajustar su contenido."** En la card solo se ajustan los desplegables que el executor declara `editable()` (proveedor, modelo, effort) y las marcas. **No propongo edición libre de instrucciones/Skills dentro de la card en la primera entrega**: rompe la correspondencia con `evidence`, con el `plan_hash` y con los hashes de verificación, y abre la puerta a que el usuario apruebe un texto distinto del que el modelo fundamentó. Para cambiar un texto: lo edita después en Settings (ya hay editores) o pide al modelo reenviar con clave nueva. Decisión D14.
4. **Faltan en su ejemplo piezas que esta migración necesita visibles arriba**: huecos (`gaps`, con los bloqueantes), supuestos, avisos de diseño, procedencia de cada texto (`evidence`), conflictos con lo existente, proveedor no disponible (bloquea Apply) y agente ocupado. Sin ellos la card parecería "todo listo" cuando no lo está.
5. **Excluir cambios no es neutro.** Desmarcar el coordinador o un agente deja el departamento no operativo o con huecos. Regla: la card calcula en vivo el veredicto previsto ("Con esta selección el departamento quedará: operativo / sin coordinador / sin flujo") usando los mismos criterios de `readiness` (13.8) y lo muestra junto al botón. Lo excluido por el usuario consta como `skipped_by_user` en `migration_status`/`verify`, nunca como "drift" ni "fallo".
6. **"Confirmación adicional" no puede ser un solo "¿Seguro?" genérico**: la fatiga de confirmaciones lo convierte en un clic automático. Se mantiene por fila (el segundo tick actual de `flags`, junto al texto que lo provoca) y solo se añade **una confirmación de conjunto cuando hay huecos bloqueantes** ("Entiendo que faltan: …").
7. **Filas que modifican algo existente** (reutilizar con actualización, Skill editada) vienen **sin marcar por defecto** (13.6); las nuevas vienen marcadas. Es una asimetría a propósito que la propuesta de Codex no contempla.

### 14.4 Especificación de la tarjeta

```
Migración · Content Lab                      origen: claude-code · token "Migración Claude"
[⚠ El departamento Content Lab ya existe, vacío. Si cancelas queda así; puedes descartarlo.]

Huecos (1 bloqueante)  Supuestos (2)  Avisos de diseño (1)       ← siempre arriba, abiertos si los hay
 ✋ Pendientes manuales (2)   ← no seleccionables; "bloqueante" resaltado

▸ Coordinador   Content Director · claude → [proveedor ▾] [modelo ▾] [effort ▾]   ⚠ inferido sin fuente
▸ Agentes (3)   Researcher · Script Writer · Reviewer  (nuevos 2, reutilizado 1, conflicto 0)
▸ Instrucciones (3)        ← texto completo + procedencia (ref + cita) al desplegar
▸ Skills (3)               ← cada una con evidence; una con enlace ⚠ abierta y con 2.º tick
▸ Flujo     1. Researcher · 2. Script Writer + Designer (en paralelo) · 3. Reviewer

Resultado previsto con esta selección: operativo con 2 pendientes manuales
[Ver detalles] [Aplicar 12 de 15 cambios]  [Descartar migración]
```

Estados de la card:
- **Pendiente**: la de arriba. Apply deshabilitado si hay `problems` (proveedor/modelo no disponible), agente ocupado, secreto en texto, flujo sin terminar (`flow.locked`), batch `stale` (botón "Pedir de nuevo al modelo"), o filas con `flags` sin su tick; cada motivo se escribe junto al botón.
- **Aplicando**: botón bloqueado, progreso por paso (viene del diario 12.4), el departamento no admite flujos.
- **Aplicada**: resumen "N creados, M reutilizados, K manuales", [Verificar] [Deshacer] [Aceptar]; Deshacer deshabilitado con motivo si algo cambió después (+ "Restaurar versión anterior" para instrucciones/Skills editados).
- **Parcialmente aplicada**: lista de lo aplicado/pendiente y [Reanudar] [Deshacer lo aplicado] [Dejar así].
- **Rechazada/caducada**: "Migración rechazada" y, si el departamento sigue intacto, [Descartar departamento vacío].
- **Departamento tras Undo**: vacío y etiquetado, con el mismo botón.

Accesibilidad y texto: ES/EN, estados con texto además de color, teclado completo, todos los textos de origen mostrados como texto plano (nunca HTML ni enlaces activos).

### 14.5 Cambios al checklist y decisiones

- PR 10 pasa a 10a/10b (ver 13.11): primero una tarjeta de **solo lectura** con cabecera, secciones y procedencia (permite revisar M1/M2 con datos reales), luego las acciones.
- Además hay que añadir al motor, para la card: cálculo del **veredicto previsto por selección** (función pura reutilizada por `verify`), y el auto-desmarcado de dependientes si la UI actual solo muestra el error del motor (verificar al empezar 10b).
- **D14**: la card solo permite ajustar desplegables (proveedor/modelo/effort) y marcas; no edita texto libre. Recomendación: sí.
- **D15**: filas de modificación de existentes sin marcar por defecto (13.6). Recomendación: sí.
- **D16**: ¿una confirmación de conjunto solo cuando hay huecos bloqueantes, además del segundo tick por fila? Recomendación: sí, solo en ese caso.

Pruebas específicas de la card: Apply deshabilitado por cada causa; desmarcar agente → dependientes desmarcados y aviso; veredicto previsto cambia con la selección; secciones con riesgo abiertas por defecto; reintentar Apply tras `stale`; estados aplicada/parcial/rechazada; e2e sobre una migración de ejemplo con proveedor no disponible, Skill con enlace, conflicto y hueco bloqueante.

### 14.6 Guía de UI del usuario (2026-12-19): integración

El usuario aprueba la sección 14 y añade (su boceto: cabecera "Workflow migration · Ready to review", fila de contadores, secciones plegables con "N changes", aviso "1 manual step remains", pie fijo `[Reject] [Apply 14 changes]`). Se adopta tal cual, con estos ajustes:

1. **Vista inicial compacta, revisión progresiva**: cabecera (estado, departamento, quién propone, "Nuevo departamento"), contadores, secciones plegadas con recuento y marcas de aviso, y pie fijo. Solo la sección Departamento y las filas con riesgo (14.3.1) vienen abiertas. Evita el "formulario enorme".
2. **Pie fijo (sticky)** con `Rechazar` y `Aplicar N cambios` siempre visibles aunque la propuesta sea extensa; junto al botón, el resultado previsto de la selección y el motivo si Apply está deshabilitado.
3. **"Edición avanzada dentro de cada sección"**: se limita a lo ya decidido en D14: desplegables de proveedor/modelo/effort y casillas por fila dentro de su sección. No hay edición de texto libre en la primera entrega (discrepancia menor con la guía; si se quisiera más adelante, requiere reenviar con `evidence` y nuevo `plan_hash`).
4. **Nunca "operativa" con pendientes críticos**: ya es la regla de `readiness` (13.8): `manual[].blocking` o `gaps` bloqueantes dan `operational_with_*`/`not_operational`, y la cabecera y el contador usan esas mismas palabras. **Guardar incompleta**: ya es válido aplicar con huecos o pendientes manuales (con la confirmación de conjunto, D16); el estado queda "Aplicada, incompleta" con la lista de lo que falta para ejecutarla, y `migration_verify` la reporta así.
5. **Advertencias distinguibles**: tres estilos con texto además de color: pendiente manual (✋), conflicto/aviso (⚠), error que impide aplicar (⛔, desactiva Apply y dice por qué).
6. **Selección coherente**: al desmarcar un agente, la card lista qué dependientes (Skills, flujo) quedan afectados y los desmarca (si la UI actual solo muestra el rechazo del motor, esto se construye en 10b).
7. **Identidad visual**: reutilizar los componentes y estilos de la tarjeta de batch actual del coordinador; ES/EN con el sistema de textos existente (el boceto está en inglés, la app tiene ambos idiomas).
8. **UI modular**: componentes separados y con props simples para poder pulir el acabado después sin tocar la lógica: `MigrationSummary` (cabecera + contadores), `MigrationSection` (plegable, recuento, marcas), `MigrationRow` (texto completo, procedencia, casilla, desplegables), `MigrationWarnings` (huecos, supuestos, avisos, manuales), `MigrationActions` (pie fijo, estados) y un hook `useMigrationCard` con la selección y el veredicto previsto. La lógica (selección, dependencias, veredicto, estados) vive en funciones puras con tests, no en los componentes.
9. **Orden de trabajo acordado**: primero la funcionalidad y la lógica con la UI modular y sobria (PR 10a/10b); el acabado visual lo hace el usuario después sobre esa base. La tarjeta implementada **todavía hay que validarla en la aplicación**: esto es solo diseño documentado.

Estados que debe mostrar la cabecera: pendiente de revisión, aplicando, aplicada, aplicada incompleta, parcialmente aplicada (recuperación necesaria), rechazada, caducada.
