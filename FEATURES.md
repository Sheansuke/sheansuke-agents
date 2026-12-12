# Features

This guide describes the product capabilities and their practical boundaries. It is a user-facing overview, not a test report: the presence of a feature here does not mean every provider, platform, or workflow has been verified.

Windows and macOS have been tested; Linux has not. Not every provider/feature combination has been verified.

## English

### Departments and reusable agents

- Organize agents, conversations, history, and project folders into departments.
- Give agents roles, instructions, skills, providers, models, and thinking settings. Add department or agent guardrails; these guide the model and are not enforced controls.
- Move agents between departments or make independent copies to adapt a role without changing the original.

### Chat and shared context

- Talk to one agent privately or address agents in a department's general chat. Mentioned agents and the coordinator can use recent general-chat context.
- Reference department files and folders with `#`; attach supported images and office documents to a conversation.

### Coordinator, flows, and Tasks

- Ask the coordinator to propose a plan, review it, then approve it to start work. Automatic plan start is optional and configurable.
- Choose a chain, staged flow, or parallel work where supported. The department scene shows agents and their turns.
- Review plan and flow activity in Tasks, including its board view. Tasks is an activity view, not a general-purpose project queue.

### Local MCP connection

- Connect compatible tools to the MCP server running on your computer. A connected client can submit work to a department; optional token permissions can inspect or propose selected team configuration changes.
- Access is local and token-scoped. By default, configuration proposals wait for review and Apply; enabling auto-accept for a token changes that behavior. Auto-start is optional and off by default. Codex is the externally tested client; do not assume every MCP client behaves identically.
- MCP does not provide unrestricted file access or a remote service.

### Files, Git, and worktrees

- Browse department files, assigned project folders, outputs, resources, and skills.
- Review Git status and diffs in the app. Worktrees are user-managed project contexts; they are not created automatically for every task or agent.
- File approvals, trash, recovery, and Undo help review changes made through the app's file tools. Undo does not cover shell commands, MCP tools, or provider-native file tools.

### Activity and local tools

- Follow recorded activity in Output, and use the integrated terminal for your own commands.
- Agents can request commands through the app's approval flow. Approved commands run with the user's operating-system permissions and are not sandboxed.
- Desktop notifications are optional. The app runs on your computer and uses provider programs and accounts you configure.

## Español

Esta guía describe las capacidades del producto y sus límites prácticos. Es un resumen para usuarios, no un informe de pruebas: que una función aparezca aquí no significa que se hayan verificado todos los proveedores, plataformas o flujos.

Windows y macOS se han probado; Linux no. No se han verificado todas las combinaciones de proveedor y función.

### Departamentos y agentes reutilizables

- Organiza agentes, conversaciones, historial y carpetas de proyectos por departamentos.
- Configura roles, instrucciones, skills, proveedor, modelo y nivel de pensamiento por agente. Añade guardrails al departamento o al agente; orientan al modelo, pero no son controles impuestos por la app.
- Mueve agentes entre departamentos o crea copias independientes para adaptar un rol sin cambiar el original.

### Chat y contexto compartido

- Habla con un agente en privado o dirígete a varios en el chat general del departamento. Los agentes mencionados y el coordinador pueden usar el contexto reciente del chat general.
- Referencia archivos y carpetas del departamento con `#`; adjunta imágenes y documentos de oficina compatibles.

### Coordinador, flujos y Tasks

- Pide al coordinador un plan, revísalo y apruébalo para iniciar el trabajo. El inicio automático del plan es opcional y configurable.
- Elige una cadena, etapas o trabajo en paralelo cuando corresponda. La escena del departamento muestra agentes y sus turnos.
- Consulta planes y actividad de flujos en Tasks, incluida la vista de tablero. Tasks muestra actividad; no es una cola de proyectos de propósito general.

### Conexión MCP local

- Conecta herramientas compatibles al servidor MCP que se ejecuta en tu computadora. Un cliente puede enviar trabajo a un departamento; los permisos opcionales por token permiten consultar o proponer cambios seleccionados en la configuración del equipo.
- El acceso es local y está limitado por token. De forma predeterminada, los cambios propuestos esperan revisión y Apply; activar la autoaceptación para un token cambia ese comportamiento. El auto-inicio es opcional y viene apagado. Codex es el cliente externo probado; no asumas que todos los clientes MCP se comportan igual.
- MCP no ofrece acceso ilimitado a archivos ni un servicio remoto.

### Archivos, Git y worktrees

- Explora archivos del departamento, carpetas de proyectos asignadas, outputs, recursos y skills.
- Revisa el estado de Git y las diferencias desde la app. Los worktrees son contextos de proyecto administrados por el usuario; no se crean automáticamente para cada tarea o agente.
- Las aprobaciones, la papelera, la recuperación y Undo ayudan a revisar cambios hechos con las herramientas de archivos de la app. Undo no cubre comandos de shell, herramientas MCP ni herramientas de archivos propias del proveedor.

### Actividad y herramientas locales

- Sigue la actividad registrada en Output y usa el terminal integrado para tus propios comandos.
- Los agentes pueden solicitar comandos mediante la aprobación de la app. Los comandos aprobados se ejecutan con los permisos del sistema operativo del usuario y no están aislados en un sandbox.
- Las notificaciones de escritorio son opcionales. La app se ejecuta en tu computadora y usa los programas y cuentas de proveedores que configures.
