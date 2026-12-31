# Features

This guide describes the product capabilities and their practical boundaries. It is a user-facing overview, not a test report: the presence of a feature here does not mean every provider, platform, or workflow has been verified.

Windows and macOS have been tested; Linux has not. Not every provider/feature combination has been verified.

## English

### Getting started

- Desktop builds configured for signed updates check GitHub Releases at startup. In Settings, choose **Check for updates** to check manually. Save your work before installing and restarting, or choose **Remind me later** to pause automatic checks for 24 hours. Web and Debian package users should update manually.
- The Microsoft Store version checks the Store instead, also when you bring it back from the tray. The Store shows its own confirmation, and Windows closes the app to update it. A new version can take a couple of hours to be offered.

- In Settings → Providers, review account status and start sign-in for supported CLI providers. Enabling a provider alone does not sign you in.

- Follow the optional first-run tour to find departments, agents, the coordinator, chats, Tasks, files, and MCP. Replay it from Settings → General → Help.

### Departments and reusable agents

- Delete a department from Settings → Agents. Choose to move its agents and private chats to the lobby or delete the agents too. Type the department name to confirm. Deletion is blocked while work is active, and linked external folders are kept.

- Open an agent’s menu in Settings or the office to edit instructions. Coordinator policy is a separate action for planning rules.

- Organize agents, conversations, history, and project folders into departments.
- Give agents roles, instructions, skills, providers, models, and thinking settings. Add department or agent guardrails; these guide the model and are not enforced controls.
- Configure external MCP servers for compatible provider clients so agents can use the tools those servers expose. Support and setup depend on the provider/client; this is separate from Sheansuke Agents' own MCP server.
- Run an agent on a local Ollama model: turn on Ollama in Settings → Providers (it shows whether Ollama is running and how many models it has), then choose Ollama when you create the agent, then the platform that runs it (Claude Code or Codex CLI) and pick the model from a list of the ones installed in Ollama (the last one you used is preselected; the form says when Ollama is not running or has no models, and has a Refresh button). The agent starts with that model and you can change it later in the agent's menu or with @ in the chat. It works in the desktop app and in the local web version, and the agent does not need the Claude Code or Codex provider enabled in Settings. Needs Ollama and that CLI installed; the model runs on your computer with no provider sign-in, and your own `~/.claude` and `~/.codex` configuration is not changed. Quality depends on the local model: small models fail more often with tools and files, and a model without tool support is refused with a message. The app makes a copy of the model with a 32k context (no extra download) because Ollama's default breaks Claude Code. Not verified offline yet.
- Move agents between departments or make independent copies to adapt a role without changing the original.

### Chat and shared context

- Talk to one agent privately or address agents in a department's general chat. Mentioned agents and the coordinator can use recent general-chat context.
- Reference department files and folders with `#`; attach supported images and office documents to a conversation.

### Coordinator, flows, and Tasks

- The office can show a quick summary of the current task and department queue when space permits. Open the existing task detail or Queue from the summary; the full views remain available from Tasks.

- Review MCP configuration requests in Tasks → Proposed changes. Task requests stay in the Inbox on the Tasks list.

- Select a file in Changes to read its current text (up to 128 KiB), including new files without a Git diff. Open Impact to load relationships automatically and follow imports between analyzed files. Both views offer Show in folder, VS Code, Cursor and Copy path.
- Plans can include acceptance criteria that you edit and approve with the plan. The Acceptance tab in Tasks shows each criterion as pending, met or not met, with the files and commands the app recorded when an agent named them, and lets you review them yourself or prepare a correction request. Only your review marks a criterion as met; nothing is evaluated automatically.
- In Acceptance, you can attach a screenshot or import an image already recorded in the task, then link it to a criterion. Open the thumbnail to inspect it and its provenance. Screenshots do not establish that a criterion is met or that the image matches the current code. Changing linked evidence makes an earlier review outdated.
- Tools connected through the inbound MCP can see who coordinates a department, read the coordinator's text answer to their request and send a follow-up about an existing task. A follow-up waits in your Inbox with where it will go and when it takes effect; you accept it, and the app refuses it if the task finished or changed meanwhile. It never approves or starts anything.
- Tools connected through the inbound MCP can also read a compact status of the office (agents, tasks running, paused or waiting for you, and what waits for your answer), ask what changed since their last query with a cursor (a query, not a notification; it keeps the latest 5,000 events or 30 days), list a provider's models and thinking levels, and choose a compatible model and level when they create an agent. A change to an existing agent's model is a proposal in Tasks → Proposed changes; with automatic accepting it applies on its own for normal agents. Anything that changes who the coordinator is, its instructions, model or skills, and every skill shared by the whole department, always waits for your own Apply; the approval card for a new coordinator shows the instructions and skills it will inherit. A token with all-departments scope sees only the work it submitted.
- For selected Git, npm and Cargo commands, expand **Allow for this department** in the approval dialog. This lets all task agents repeat the exact command in the same folder until revoked in Agent commands. Scripts can change. Direct chats still ask every time.

- Open a task in a full-width workspace to inspect recorded changes and explore direct relative imports. The textual search can miss dependencies and does not confirm regressions.

- With configuration proposals enabled, ask the coordinator to evaluate your team against authorized project files. It can reuse agents and prepare minimal changes for your review.
- Ask the coordinator to propose a plan, review it, then approve it to start work. Automatic plan start is optional and configurable.
- When something indispensable is missing, the coordinator asks one question and holds that request until you answer in the general chat or cancel it. Other tasks of the department can go on, however many questions are waiting. With planning off, you choose whether a message answers the question or starts a separate request. The plan that follows your answer always waits for your approval, even with automatic start. Minor details become assumptions in the plan.
- While the coordinator works, the status line above the composer names its current step (from the last tool it used: team, files, a Skill, an agent's instructions, the plan or the configuration proposal) and how long it has been working, and the general chat shows a "working" item until it answers. The step is a hint, not a full log: the model's own thinking is not shown there (see Output).
- Choose a chain, staged flow, or parallel work where supported. The department scene shows agents and their turns.
- Review plan and flow activity in Tasks, including its board view.
- Prepare tasks ahead of time in Tasks → Backlog: a draft keeps a title, description, optional acceptance criteria, reference files in the department's folders and small reference images. Saving or editing a draft never starts anything or uses quota. Reference images are copied when you queue the draft and given to the coordinator and the task's agents as images; they are not the acceptance evidence of the result.
- Send a draft to the department's queue (Tasks → Queue). The queue runs one task at a time, in order, through the coordinator: it starts the next one only when the department is free (manual work goes first), the coordinator's plan still waits for your approval, permissions are asked as usual, and enqueueing never turns on auto-start. A failed, stopped or discarded task pauses the queue with the reason; you resume it. You can reorder and remove waiting tasks, pause and resume, and choose to continue after a task finishes or only after you review its criteria. A queued draft keeps the version that was queued; if you edit it afterwards the queue says so and you choose whether to update it. The queue survives closing the app and never starts a task twice.
- Open a finished or paused task to see a review summary with links to recorded steps and file operations. Undone operations and simulated runs are labeled. Tests mentioned by agents are not automatically verified; shell and MCP changes may be outside the file log.
- Choose **Check evidence** in the summary to inspect current Git diffs for recorded paths and command results for the flow. Diffs may include later or unrelated edits. Check which commands are tests yourself.
- Optional, off by default per department: let the coordinator propose team changes when you ask it in chat (activate, deactivate or reorder agents, parallel stages or a chain, and new agents copied from an existing one). You review one card with a checkbox per change, can edit a new agent's provider, model and thinking level (only providers and models you enabled are offered; an unavailable one blocks Apply; the coordinator suggests a provider per role with a one-line reason, and it names a model only when you selected models for that provider), and Apply is all or nothing. Undo per batch is refused if something changed afterwards; Accept keeps the batch and closes its card, after which it can no longer be undone from the card. You can also ask it to create Skills (for existing agents or new agents of the same proposal) or to edit an existing agent's own Skills: the card shows the new SKILL.md, a line diff for edits with a "rewrite" marker, and how the Skills budget is affected. New text that adds links, commands, credential files, "ignore the instructions"-style phrases or long encoded text is flagged and needs a second tick; something that looks like a key blocks Apply; an agent that is working blocks its rows. Undo of a new Skill moves it to the Skills trash and Undo of an edit puts the previous text back; if you edited the Skill afterwards, Undo is refused and "Restore previous version…" proposes the old text as a new card. You can also ask it to change an existing agent's provider, model or thinking level ("put Ana on medium" is read as the thinking level, not a model): the card shows a Now/After table per field, the same dropdowns, and warnings that the agent's next chat reply starts a new session, that a provider switch changes tools, approvals and cost, that a higher level costs more, or that the chosen provider's quota is low or used up; Undo puts the previous values back. Ollama agents and the coordinator are not changed this way. You can also ask it to rewrite an existing agent's instructions ("make the developer always write tests"): it reads the current text first, the card shows a line diff with a "rewrite" marker, the reason and the length against the 8,000-character limit, and the same detector applies (flagged lines need a second tick, something that looks like a key blocks Apply, a working agent blocks its row); Undo puts the previous text back, and if you edited the instructions afterwards "Restore previous version…" proposes the old text as a new card. The coordinator's own instructions, Skills and settings are only changed by you, in Settings. It never deletes, renames or moves anything, and never touches department or folder Skills; Skill, instructions and settings proposals are refused when the request came from the inbound MCP rather than from you in the chat. The coordinator sees only the first 160 characters of the first line of each agent's instructions.
- Drag the centered vertical handle on the Tasks panel edge to resize it and give the board more or less room.

### Connect agents to external MCP servers

- Configure MCP servers for compatible provider clients so agents can use the tools those servers expose. The provider/client determines which MCP features are available and how those servers are configured.
- This connects agents outward to other services; it is separate from the inbound MCP server that lets another app connect to Sheansuke Agents.

### Let external apps connect to Sheansuke Agents

- Turn on the MCP server on your computer and connect a compatible client with a scoped token. It can submit a task to a department, check task/plan status, and—when that token has the matching optional permissions—inspect agents and flows, create empty departments or agents, or propose changes to instructions, skills, flow order, coordinator assignment, and department placement.
- In Settings → MCP you can let a token read the backlog and queue, edit drafts, or also queue them and take waiting ones out (off by default, per token). Drafts and queue requests carry the caller's own id, so a repeated or simultaneous request returns the original instead of making a second one. A token only reaches its own department; a token for all departments reaches only the drafts it wrote. Reference images sent through MCP are limited to small files (the request cap is 64 KiB); larger ones are added in the app. A queued task from an outside tool never auto-approves its plan, even in a department with auto-start on.
- By default, proposed configuration changes wait for review and Apply. Auto-accept for a token and coordinator auto-start for a department are optional settings and off by default.
- The server is local and token-scoped. It does not grant arbitrary file access or unrestricted remote control. Codex is the externally tested client; do not assume every MCP client behaves identically.

### Files, Git, and worktrees

- Browse department files, assigned project folders, outputs, resources, and skills.
- Drag the centered vertical handle on the Files panel edge to resize it to fit your workspace.
- In a coordinator draft, assign the same stage to agents that can work together. Later stages wait for all earlier results. This changes only that plan. Proposed stage overrides or isolation require review even with auto-start.
- Worktree defaults to Manual and keeps the department selection. Select a full Git project without an active worktree to create one on approval from a local branch. Automatic applies only to this plan and creates one checkout if any participating task declares file changes. The checkout becomes the department selection and stays selected. Uncommitted changes stay behind. If creation is interrupted, inspect Worktrees and select the existing checkout manually before retrying. Nothing is pushed or published.
- Tasks shows the Git checkout, branch, and starting commit captured when a flow began in its Delivery context tab. Older flows may have no snapshot.
- Delivery review compares the task checkout against a local base branch and lists recorded command results. For managed worktrees, approve publishing to an HTTPS GitHub origin and creating a draft PR using the signed-in GitHub CLI. The remote base must match the local base. Refresh the PR state manually. Cleanup requires a merged PR at the same commit, no local or ignored files, and no active selection or unfinished flow. The local branch remains. Delivery metrics count recorded action attempts and elapsed time from task creation to confirmed publication.
- File approvals, trash, recovery, and Undo help review changes made through the app's file tools. Undo does not cover shell commands, MCP tools, or provider-native file tools.

### Activity and local tools

- The Dashboard's Current work section shows paused, awaiting-approval and running tasks and pending MCP Inbox requests across departments. Select a category to see up to five recent items and open the task or department Inbox. It refreshes while visible and keeps the last data with a warning if a refresh fails.

- Open the Dashboard from the sidebar to see each enabled provider's plan limits (percent remaining, window length and reset time when the provider reports them, with the cards that need attention first) and a summary of the activity Sheansuke Agents recorded. It sits over the office, so agents and processes keep running; unknown values are shown as unavailable, never as 0% or 100%. Ollama shows its status and installed models, since local models have no plan quota. Activity covers only what the app recorded: failed direct chat replies are not saved, a flow step keeps only its latest attempt, older replies have no details, and there is no cost estimate or chart yet. A Department selector scopes the activity to one department and lists its agents (requests, failures, tokens per provider, never added across providers, and average duration; deleted agents are marked). Private chat replies count under the agent's current department, because the chat moves with the agent; plan limits do not change with the department.
- Prepare a beta bug report in Help, review the report details and technical diagnostics, then explicitly confirm before sending it to the maintainer through Cloudflare to a private Notion database. Diagnostics are generated locally and redaction is best effort; inspect the content and remove anything private before sending. The existing web report form remains available.
- Follow recorded activity in Output, and use the integrated terminal for your own commands.
- Agents can request commands through the app's approval flow. Approved commands run with the user's operating-system permissions and are not sandboxed.
- Settings → Permissions → Commands shows history, cancellation and revocable permissions. Ask first honors exact task grants. Remember also enables exact department grants for eligible commands. Automatic additionally allows only git --version, git status, git status --short and git diff --stat in authorized folders with Git checks. Direct chats always ask. Changing mode affects future requests. Only trust projects you know. Shell commands can reach the network, read sensitive files and bypass Undo.
- Desktop notifications are optional. Enabled alerts can appear in the foreground, except for replies in the active department. The app runs on your computer and uses provider programs and accounts you configure.

## Español

Esta guía describe las capacidades del producto y sus límites prácticos. Es un resumen para usuarios, no un informe de pruebas: que una función aparezca aquí no significa que se hayan verificado todos los proveedores, plataformas o flujos.

Windows y macOS se han probado; Linux no. No se han verificado todas las combinaciones de proveedor y función.

### Primeros pasos

- Las versiones de escritorio con firma de actualizaciones configurada consultan GitHub Releases al iniciar. En Ajustes, usa **Buscar actualizaciones** para comprobarlo manualmente. Guarda tu trabajo antes de instalar y reiniciar o elige **Recordarme después** para pausar las comprobaciones automáticas durante 24 horas. Si usas la versión web o el paquete Debian, actualiza manualmente.

- En Ajustes → Proveedores, consulta el estado de la cuenta e inicia sesión en los CLI compatibles. Activar un proveedor no inicia sesión automáticamente.

- Recorre la guía opcional del primer inicio para conocer departamentos, agentes, coordinador, chats, Tasks, archivos y MCP. Puedes volver a abrirla desde Ajustes → General → Ayuda.

### Departamentos y agentes reutilizables

- Abre el menú del agente en Ajustes o en la oficina para editar instrucciones. La política del coordinador se abre por separado para configurar la planificación.

- Organiza agentes, conversaciones, historial y carpetas de proyectos por departamentos.
- Configura roles, instrucciones, skills, proveedor, modelo y nivel de pensamiento por agente. Añade guardrails al departamento o al agente; orientan al modelo, pero no son controles impuestos por la app.
- Configura servidores MCP externos para clientes de proveedores compatibles y permite que los agentes usen las herramientas que ofrecen. El soporte y la configuración dependen del proveedor/cliente; esto es distinto del servidor MCP propio de Sheansuke Agents.
- Ejecuta un agente con un modelo local de Ollama: activa Ollama en Ajustes → Proveedores (muestra si Ollama está en ejecución y cuántos modelos tiene) y elige Ollama al crear el agente, luego la plataforma que lo ejecuta (Claude Code o Codex CLI) y el modelo en una lista de los instalados en Ollama (se preselecciona el último que usaste; el formulario avisa si Ollama no está en ejecución o no tiene modelos, y tiene un botón Actualizar). El agente empieza con ese modelo y puedes cambiarlo después en el menú del agente o con @ en el chat. Funciona en la app de escritorio y en la versión web local, y el agente no necesita tener activado el proveedor Claude Code o Codex en Ajustes. Necesita Ollama y ese CLI instalados; el modelo corre en tu equipo sin iniciar sesión en el proveedor, y tu configuración de `~/.claude` y `~/.codex` no se modifica. La calidad depende del modelo local: los modelos pequeños fallan más con herramientas y archivos, y un modelo sin soporte de herramientas se rechaza con un mensaje. La app crea una copia del modelo con contexto de 32k (sin descarga adicional) porque el valor por defecto de Ollama rompe Claude Code. Aún no verificado sin conexión.
- Mueve agentes entre departamentos o crea copias independientes para adaptar un rol sin cambiar el original.

### Chat y contexto compartido

- Habla con un agente en privado o dirígete a varios en el chat general del departamento. Los agentes mencionados y el coordinador pueden usar el contexto reciente del chat general.
- Referencia archivos y carpetas del departamento con `#`; adjunta imágenes y documentos de oficina compatibles.

### Coordinador, flujos y Tasks

- Revisa las solicitudes de configuración de MCP en Tareas → Cambios propuestos. Las peticiones de tareas siguen en la bandeja de la lista de tareas.

- En Cambios, selecciona un archivo para leer el texto actual (hasta 128 KiB), incluso si es nuevo y no tiene diff de Git. Impacto carga las relaciones al entrar y permite seguir imports entre archivos analizados. Ambas vistas permiten mostrar el archivo en su carpeta, abrirlo en VS Code o Cursor y copiar la ruta.
- Los planes pueden incluir criterios de aceptación que editas y apruebas con el plan. La pestaña Aceptación de Tareas muestra cada criterio como pendiente, cumplido o no cumplido, con los archivos y comandos que la app registró cuando un agente los nombró, y te deja revisarlos tú o preparar una petición de corrección. Solo tu revisión marca un criterio como cumplido; nada se evalúa solo.
- En Aceptación puedes adjuntar una captura o importar una imagen registrada en la tarea y vincularla a un criterio. Abre la miniatura para consultar la imagen y su procedencia. La captura no confirma el cumplimiento ni su vigencia respecto al código actual. Cambiar la evidencia vinculada deja desactualizada una revisión anterior.
- Las herramientas conectadas por el MCP entrante pueden ver quién coordina un departamento, leer la respuesta de texto del coordinador a su solicitud y enviar un seguimiento sobre una tarea existente. El seguimiento espera en tu bandeja con su destino y el momento en que se aplicará; tú lo aceptas, y la app lo rechaza si la tarea terminó o cambió mientras tanto. Nunca aprueba ni inicia nada.
- Cuando falta algo indispensable, el coordinador hace una pregunta y retiene esa solicitud hasta que respondas en el chat general o la canceles. Las demás tareas del departamento pueden continuar, sin importar cuántas preguntas haya en espera. Con la planificación apagada, eliges si un mensaje responde la pregunta o empieza una solicitud independiente. El plan que sigue a tu respuesta siempre espera tu aprobación, también con inicio automático. Los detalles menores quedan como supuestos en el plan.
- Para ciertos comandos de Git, npm y Cargo, despliega **Permitir en este departamento** al aprobar. Todos los agentes de las tareas podrán repetir ese comando exacto en la misma carpeta hasta que revoques el permiso en la actividad de comandos. Los scripts pueden cambiar. Los chats directos siguen pidiendo aprobación.

- Abre una tarea a pantalla completa para revisar cambios registrados y explorar imports relativos directos. La búsqueda textual puede omitir dependencias y no confirma regresiones.

- Con las propuestas de configuración habilitadas, pide al coordinador evaluar el equipo según los archivos autorizados del proyecto. Puede reutilizar agentes y preparar cambios mínimos para tu revisión.
- Pide al coordinador un plan, revísalo y apruébalo para iniciar el trabajo. El inicio automático del plan es opcional y configurable.
- Elige una cadena, etapas o trabajo en paralelo cuando corresponda. La escena del departamento muestra agentes y sus turnos.
- Consulta planes y actividad de flujos en Tasks, incluida la vista de tablero. Tasks muestra actividad; no es una cola de proyectos de propósito general.
- Abre una tarea terminada o pausada para consultar el resumen de revisión y sus enlaces a los pasos y operaciones de archivos registrados. Se indican las operaciones deshechas y las ejecuciones simuladas. Las pruebas mencionadas por agentes requieren revisión; los cambios por shell y MCP pueden quedar fuera del registro.
- Elige **Consultar evidencia** para abrir los diffs actuales de Git de las rutas registradas y los resultados de comandos del flujo. Los diffs pueden incluir cambios posteriores o ajenos. Revisa cuáles comandos corresponden a pruebas.
- Ajusta horizontalmente el tamaño del panel Tasks para darle más o menos espacio al tablero.

### Conectar agentes a servidores MCP externos

- Configura servidores MCP para clientes de proveedores compatibles y permite que los agentes usen las herramientas que ofrecen. El proveedor/cliente determina qué funciones MCP están disponibles y cómo se configuran esos servidores.
- Esto conecta a los agentes hacia servicios externos; es distinto del servidor MCP entrante que permite que otra app se conecte a Sheansuke Agents.

### Permitir que otras apps se conecten a Sheansuke Agents

- Enciende el servidor MCP en tu computadora y conecta un cliente compatible con un token limitado. Puede enviar tareas a un departamento y consultar estado/planes; con permisos opcionales, también puede consultar agentes y flujos, crear departamentos o agentes vacíos, y proponer cambios en instrucciones, skills, orden del flujo, coordinador o departamento.
- De forma predeterminada, los cambios propuestos esperan revisión y Apply. La autoaceptación por token y el inicio automático de planes por departamento son opciones y vienen apagados.
- El servidor es local y está limitado por token. No concede acceso arbitrario a archivos ni control remoto ilimitado. Codex es el cliente externo probado; no asumas que todos los clientes MCP se comportan igual.

### Archivos, Git y worktrees

- Explora archivos del departamento, carpetas de proyectos asignadas, outputs, recursos y skills.
- Ajusta horizontalmente el tamaño del panel Archivos al espacio de trabajo.
- En el borrador del coordinador, asigna la misma etapa a quienes pueden trabajar juntos. Las siguientes esperan los resultados anteriores. El cambio solo afecta a ese plan. Las propuestas de etapas propias o aislamiento requieren revisión incluso con inicio automático.
- Worktree usa Manual por defecto y conserva la selección del departamento. Selecciona un proyecto Git completo sin worktree activo para crear uno al aprobar desde una rama local. Automático solo aplica a ese plan y crea un checkout si alguna tarea participante declara cambios de archivos. Queda seleccionado en el departamento. Los cambios sin confirmar permanecen en el original. Tras una interrupción, revisa Worktrees y selecciona manualmente el checkout existente antes de reintentar. No se publica nada.
- La pestaña Contexto de entrega de Tasks muestra el checkout, la rama y el commit inicial capturados al iniciar el flujo. Los flujos anteriores pueden carecer de ese registro.
- La revisión de entrega compara el checkout con una rama base local y muestra los resultados de comandos registrados. En worktrees administrados puedes aprobar la publicación y creación de un PR en borrador mediante la sesión de GitHub CLI. La base remota debe coincidir con la local. Actualiza el estado del PR manualmente. La limpieza exige un PR fusionado en el mismo commit, ausencia de archivos locales o ignorados y ningún uso activo. La rama local se conserva. Las métricas cuentan intentos registrados y tiempo desde la creación hasta la publicación confirmada.
- Las aprobaciones, la papelera, la recuperación y Undo ayudan a revisar cambios hechos con las herramientas de archivos de la app. Undo no cubre comandos de shell, herramientas MCP ni herramientas de archivos propias del proveedor.

### Actividad y herramientas locales

- La sección Trabajo en curso del Dashboard muestra tareas en pausa, por aprobar y en curso, además de solicitudes pendientes del Inbox MCP de todos los departamentos. Selecciona una categoría para ver hasta cinco elementos recientes y abrir la tarea o el Inbox del departamento. Se actualiza mientras está visible y avisa si conserva datos anteriores tras un fallo.

- Prepara un reporte de error de la beta desde Ayuda, revisa los datos y el bloque técnico, y confirma explícitamente antes de enviarlo al mantenedor mediante Cloudflare a una base privada de Notion. Los diagnósticos se generan localmente y la redacción de datos sensibles es aproximada; revisa el contenido y elimina cualquier dato privado antes de enviarlo. El formulario web sigue disponible.

- Abre el Dashboard desde la barra lateral para ver los límites del plan de cada proveedor habilitado (porcentaje restante, duración de la ventana y hora de reinicio cuando el proveedor los informa, con las tarjetas que requieren atención primero) y un resumen de la actividad que registró Sheansuke Agents. Se coloca sobre la oficina, así que los agentes y procesos siguen en marcha; lo desconocido se muestra como no disponible, nunca como 0 % o 100 %. Ollama muestra su estado y los modelos instalados, porque los modelos locales no tienen cuota de plan. La actividad cubre solo lo que la app registró: las respuestas de chat directo que fallan no se guardan, un paso de flujo conserva solo su último intento, las respuestas antiguas no tienen detalles y todavía no hay estimación de costo ni gráfico. Un selector de Departamento limita la actividad a un departamento y lista sus agentes (solicitudes, fallos, tokens por proveedor, nunca sumados entre proveedores, y duración media; los agentes eliminados se marcan). Las respuestas de chat privado cuentan en el departamento actual del agente, porque el chat se mueve con él; los límites del plan no cambian con el departamento.
- Sigue la actividad registrada en Output y usa el terminal integrado para tus propios comandos.
- Los agentes pueden solicitar comandos mediante la aprobación de la app. Los comandos aprobados se ejecutan con los permisos del sistema operativo del usuario y no están aislados en un sandbox.
- Ajustes → Permisos → Comandos muestra historial, cancelación y permisos revocables. Preguntar primero respeta permisos exactos de tarea. Recordar habilita también los permisos exactos de departamento para comandos admitidos. Automático solo añade git --version, git status, git status --short y git diff --stat en carpetas autorizadas con controles Git. Los chats directos siempre preguntan. Cambiar el modo afecta a las próximas solicitudes. Usa proyectos de confianza. El shell puede acceder a la red y a archivos sensibles y sus efectos quedan fuera de Undo.
- Las notificaciones de escritorio son opcionales. Los avisos activados también pueden aparecer en primer plano, salvo las respuestas del departamento activo. La app se ejecuta en tu computadora y usa los programas y cuentas de proveedores que configures.
