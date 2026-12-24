<a id="top"></a>

<div align="center">

<img width="128" alt="Icono de Sheansuke Agents" src="assets/brand/app-icon-1024.png" />

<h1>Sheansuke Agents</h1>

<p>Creado por <a href="https://github.com/Sheansuke">Jean Suero (Sheansuke)</a></p>

<p><strong>Tu equipo de agentes de IA, organizado a tu manera.</strong></p>

<p>
<img src="https://img.shields.io/badge/estado-MVP-D68265?style=for-the-badge&labelColor=1B2A2E" alt="Estado: MVP">
<img src="https://img.shields.io/github/last-commit/Sheansuke/sheansuke-agents/main?style=for-the-badge&label=%C3%BAltima%20actualizaci%C3%B3n&color=4F998B&labelColor=1B2A2E" alt="Última actualización en main">
<img src="https://img.shields.io/badge/Windows-verificado-4F998B?style=for-the-badge&labelColor=1B2A2E" alt="Windows: verificado">
<img src="https://img.shields.io/badge/macOS-verificado-4F998B?style=for-the-badge&labelColor=1B2A2E" alt="macOS: verificado">
<img src="https://img.shields.io/badge/Linux-sin%20verificar-8A8F98?style=for-the-badge&labelColor=1B2A2E" alt="Linux: sin verificar">
<img src="https://img.shields.io/badge/Rust%20%C2%B7%20Tauri%20%C2%B7%20React-4C6FB8?style=for-the-badge&labelColor=1B2A2E" alt="Rust, Tauri, React">
<a href="LICENSE"><img src="https://img.shields.io/badge/Apache--2.0-D3C0F5?style=for-the-badge&labelColor=1B2A2E" alt="Licencia: Apache 2.0"></a>
</p>

<p>
<a href="README.md"><strong>English</strong></a> &bull;
<a href="#instalar"><strong>Instalar</strong></a> &bull;
<a href="#funciones"><strong>Funciones</strong></a> &bull;
<a href="FEATURES.md"><strong>Guía de funciones (inglés y español)</strong></a> &bull;
<a href="CHANGELOG.md"><strong>Historial de cambios</strong></a> &bull;
<a href="docs/FAQ.es.md"><strong>Preguntas frecuentes</strong></a> &bull;
<a href="docs/TERMS.es.md"><strong>Términos</strong></a> &bull;
<a href="#informar-de-un-error"><strong>Informar de un error</strong></a>
</p>

<br/>

<p>
Crea agentes con roles, instrucciones y skills propias. Organízalos por departamentos, elige quién participa y
coordina su trabajo desde una oficina visual. Habla directamente con un agente o describe tu objetivo al coordinador
para que te proponga un plan. <strong>Tu equipo, tus proyectos, tu forma de trabajar.</strong>
</p>

</div>

> **MVP en desarrollo activo.** Las funciones siguen en pruebas y mejoras; los comentarios y reportes de errores de la comunidad ayudan a orientar el trabajo.
> Windows y macOS se han probado; Linux aún no. No se han verificado todas las funciones ni combinaciones de proveedores.
> El instalador de Windows **no está firmado**, así que Windows SmartScreen avisará (ver [Instalar](#instalar)).
> **Haz copias de seguridad de las carpetas que das a los agentes.**

---

## Un equipo flexible para cada tarea

- **Coordina hablando.** Describe tu objetivo al coordinador, revisa y ajusta el plan que propone y apruébalo para iniciar el flujo.
- **Elige quién participa.** Activa solo los agentes que necesitas y organiza su trabajo en cadena, por etapas o en paralelo. La oficina visual muestra sus turnos y actividad.
- **Define tus agentes y reutilízalos.** Asigna a cada uno instrucciones y skills propias; muévelo entre departamentos, cámbialo a otro proveedor sin reconstruir su configuración o crea una copia independiente para otro proyecto.
- **Trabaja con el contexto de tu proyecto.** Cada departamento reúne su equipo, conversaciones y carpetas. Habla con un agente en privado o menciónalo en el chat general.
- **Usa tus propias cuentas.** La aplicación ejecuta en tu computadora los clientes de proveedores compatibles con tus sesiones existentes.
- **La app no envía telemetría.** Una revisión del código de la versión 0.1.0 no encontró analítica ni informes de errores de Sheansuke Agents (no es una auditoría del tráfico de red). Los proveedores y servidores MCP que conectes tienen sus propias políticas; consulta [Seguridad](SECURITY.es.md).
- **Mantén el control de tus archivos.** La app solicita aprobación para operaciones fuera de las carpetas permitidas y ciertos accesos sensibles; ofrece papelera y recuperación de versiones anteriores, como se detalla en [Funciones](#funciones).

Por ejemplo: de cuatro agentes en un departamento, activa solo al arquitecto y al revisor. Describe el objetivo al
coordinador, revisa su propuesta y observa cómo se organiza el trabajo. Cuando necesites ese rol en otro proyecto,
mueve el agente o duplícalo y adapta la copia.

## Tus propias suscripciones

Sheansuke Agents no tiene modelos propios ni vende acceso a IA. Maneja en tu computadora los programas oficiales de
**Claude Code**, **Codex** y **Antigravity**, con sesión iniciada con **tus propias cuentas**, así que tus agentes usan
los planes que ya pagas. Cada usuario es responsable de sus cuentas, de los límites de su plan y de cumplir los
términos de cada proveedor; los proveedores pueden limitar, cambiar o prohibir el uso automatizado o de terceros de sus
productos, y el proyecto no puede prometer que no lo harán. La app nunca pide claves de API y quita las variables de
API de los programas que lanza. Ver las [preguntas frecuentes](docs/FAQ.es.md) y los
[términos de uso](docs/TERMS.es.md) (en inglés: [FAQ](docs/FAQ.md), [Terms](docs/TERMS.md)).

## Funciones

Consulta la [guía de funciones](FEATURES.md) para ver un resumen de las capacidades y sus límites.

### Departamentos como espacios de trabajo

Un **departamento** es un espacio de trabajo con su propia carpeta (`resources/`, `outputs/`, skills), sus agentes, chats
e historial. Asigna a un departamento carpetas extra de tus proyectos reales: los agentes trabajan ahí sin copiar nada.
Los agentes que aún no has ubicado esperan en el lobby y se pueden mover o duplicar entre departamentos. Las copias
son independientes, por lo que puedes adaptarlas sin cambiar el agente original.

### Agentes con roles

Cada agente tiene un proveedor (Claude, Codex o Antigravity), un nombre, un modelo predeterminado e **instrucciones** que
definen su rol (puedes soltar un archivo `.md` en el cuadro de instrucciones). Dales **skills** (por agente o compartidas
por el departamento; importación de `.zip` arrastrando) y conecta **servidores MCP** que configures tú.

Los **guardrails** son reglas cortas de «siempre» o «nunca» en forma de lista de tareas, por departamento y por agente (por
ejemplo «no toques los tests», «usa siempre TypeScript»). Se añaden al final de cada turno, primero las del departamento,
que ganan si hay conflicto, y el coordinador de planificación también las ve. En esta primera versión son una guía para el
modelo, no controles que la app imponga, y solo se editan en la app (ninguna herramienta MCP externa puede cambiarlas). El
panel muestra cuántos caracteres añaden a cada turno.

### Chat con referencias `#` y adjuntos

Habla con un agente en su chat privado o menciónalo con `@nombre` en el chat general. El chat general conserva contexto
reciente compartido para los agentes que convocas y el coordinador. Escribe `#` para señalar un archivo o carpeta del
departamento. Adjunta archivos con el botón **+** o arrastrándolos al chat:

- las imágenes (PNG, JPEG, GIF, WebP) llegan al agente como imágenes reales; las grandes se reducen automáticamente para el modelo y el original no se toca;
- los PDF, Word, PowerPoint, Excel y OpenDocument se leen en local y el texto llega al agente;
- todo lo demás, vídeos incluidos, viaja como ruta con una nota de que el agente no puede abrirlo. No hay límite de tamaño; los archivos grandes se copian por partes con una barra de progreso.

### Flujos, etapas en paralelo y coordinador

En Ajustes → Coordinador puedes elegir una política global o personalizarla por departamento. Ajusta cómo pregunta el coordinador, cómo trata las solicitudes simples y cómo utiliza el equipo. Puedes previsualizar el prompt completo y restaurar los valores predeterminados. Las reglas protegidas de la app siguen vigentes.

La oficina se adapta a la altura disponible de la ventana. Arrastra el control bajo la escena para redimensionarla o pulsa Inicio cuando tenga el foco para restablecer su tamaño.

Pon agentes en un orden para ejecutar un **flujo**: cada paso entrega su resultado al siguiente, y los agentes pueden
pedir tu aprobación en medio. Las etapas pueden correr **en paralelo**. Un departamento puede tener un **coordinador** que
lee tu petición, propone un plan (etapas y tareas) y, cuando lo editas y apruebas, lo convierte en un flujo.

### Tú mantienes el control

- **Aprobaciones de archivos:** los agentes usan libremente las carpetas del departamento; lo que esté fuera, los archivos sensibles (claves, `.env`) y los enlaces esperan tu aprobación en una tarjeta. La ejecución de shell nativa de Antigravity está bloqueada; para proponer un comando no interactivo, debe usar `run_command` de la app, que pide aprobación en una tarjeta. Lo borrado va a una papelera de la que puedes restaurar, y se guarda la versión anterior de un archivo reemplazado.
- **Deshacer:** restaura cambios por respuesta, flujo o paso. Solo cubre las herramientas de archivos de la app; no cubre comandos de shell, herramientas MCP ni las herramientas de archivos propias de Antigravity.
- **Cambios de Git:** consulta el estado de los repositorios y sus diferencias. La pestaña Worktrees permite administrar y seleccionar worktrees de proyecto; no crea uno aislado automáticamente para cada tarea o agente. Sheansuke Agents no prepara archivos para commit ni hace commits.
- **Comandos solicitados por agentes:** un agente puede pedir un comando no interactivo mediante el flujo de aprobación de la app. Los comandos aprobados se ejecutan con los permisos del sistema operativo y no están aislados en un sandbox; quedan fuera de las protecciones de aprobación de archivos y Undo.
- **Explorador de archivos** lateral, un **terminal y panel de salida** inferior, y la escena de oficina en pixel art que muestra quién trabaja.
- **Notificaciones** (apagadas por defecto) cuando una respuesta, el resultado de un flujo o una aprobación te necesita, con un diagnóstico en Ajustes.
- Interfaz en inglés y español.

El terminal integrado es para ti; los comandos solicitados por agentes usan un flujo de aprobación separado.

### Dejar que otras herramientas pasen trabajo a un departamento (opcional, apagado por defecto)

Ajustes → MCPs → **Dejar que otras herramientas se conecten** inicia un servidor MCP local en `127.0.0.1` (puerto 4391 por
defecto, ruta `/mcp`) para que una herramienta del mismo equipo, como Codex o Claude Code, deje una petición al coordinador
de un departamento. Está apagado hasta que lo enciendes y cada herramienta necesita una **llave** que creas en la app. La app
guarda solo el hash SHA-256 de cada llave y te muestra la llave una sola vez.

Cada llave tiene un alcance que eliges al crearla:

- **Un departamento** (el predeterminado, y lo que son todas las llaves creadas antes de que existieran los alcances): solo
  puede enviar a ese departamento y nunca ve los nombres de tus otros departamentos. Pedir otro departamento se rechaza.
- **Todos los departamentos** (opcional, con etiqueta clara en la lista de llaves): puede listar tus departamentos (id y
  nombre) y elegir a cuál va una petición. Al agente se le indica que te sugiera el departamento y envíe solo cuando tú lo
  confirmes.

Lo que expone el servidor, y nada más:

| Herramienta | Tipo | Qué puede hacer | Qué no puede hacer |
| --- | --- | --- | --- |
| `list_departments` | Lectura | Lista los departamentos a los que la llave puede enviar (solo id y nombre). Una llave de un departamento ve solo el suyo. | Mostrar nada más de los departamentos, ni departamentos fuera del alcance de la llave. |
| `submit_task` | **Escritura** (la única) | Deja una petición **pendiente** en la bandeja del departamento elegido. | Ejecutar nada. No empieza hasta que aceptas el elemento en la app y luego apruebas el plan del coordinador. |
| `list_tasks` | Lectura | Lista el estado de las tareas del departamento de la llave y las peticiones que esa misma llave dejó. Una llave de todos los departamentos lista solo las suyas. | Leer chats, salidas de los agentes ni archivos. |
| `get_task_status` | Lectura | Estado de una tarea del departamento o de una petición propia: pasos, el resumen y el error que reportaron los agentes, y las rutas de los archivos que cambiaron. | Leer el contenido de tus archivos o chats, ni reintentar o detener nada. |
| `get_plan` | Lectura | Devuelve el plan de una tarea y su `plan.md` tal como lo escribió la app. | Editarlo ni aprobarlo (editar el archivo no tiene efecto). |
| `get_office_status` | Lectura | Un resumen compacto de lo que la llave puede ver: coordinador y planificación, agentes (lo configurado y, solo si la app lo confirma, `running`, `waitingApproval`, `idle` o `unknown`), tareas en curso, pausadas o esperando tu decisión, y lo que espera tu respuesta. | Mostrar otras tareas a una llave de todos los departamentos (ve solo las suyas) ni tratar «habilitado» como «trabajando». |
| `get_office_events` | Lectura | Qué cambió desde la última consulta de la herramienta, con un cursor: sus peticiones, planes, flujos, aprobaciones pendientes y (con acceso a la configuración) cambios de agentes. Solo identidades, tipos y horas. | Avisar por su cuenta: es una consulta, no una suscripción. Guarda los últimos 5.000 eventos o 30 días y no lleva texto de tareas. |

Con el acceso por defecto (**solo tareas**), ninguna herramienta puede ejecutar un agente, aprobar un plan, detener o reintentar una tarea, leer tus archivos, chats o
salidas de los agentes, ni editar nada. El texto que llega por la bandeja es de otra herramienta, no tuyo: lo lees y decides.
Cada llave se limita a 10 envíos por minuto, un departamento admite como máximo 50 elementos pendientes y cada llamada queda
en la lista de actividad de la app con el nombre de la llave (nunca su valor ni el texto de la petición). Los ejemplos de
conexión que se muestran al crear una llave siguen la ayuda de `mcp add` de cada cliente y no se probaron de punta a punta
con todas las versiones.

#### Opcional: acceso a agentes y departamentos (apagado salvo que lo elijas por llave)

Al crear una llave (o después, en sus ajustes) puedes darle acceso de **lectura** o **escritura** a agentes y departamentos.
Herramientas añadidas solo para esas llaves: `list_agents` (compacto: proveedor, modelo, nivel, rol y lugar en el flujo), `get_agent` (añade las instrucciones y las
skills que le aplican: las suyas y las compartidas del departamento, con la precedencia de la app), `get_flow`, `get_coordinator`, `get_proposal_status`,
`list_models` (los modelos de un proveedor y el nivel que ofrece cada uno, según su cliente oficial y marcados con lo que seleccionaste en Ajustes) (lectura);
`create_department` (solo llaves de todos los departamentos) y `create_agent`, que también acepta `model` y `effort` opcionales (escritura); `propose_set_instructions`,
`propose_add_skill`, `propose_set_flow`, `propose_set_coordinator` (asignar, reemplazar o quitar el coordinador del departamento y encender o apagar la planificación),
`propose_set_agent_model` (modelo y nivel de un agente que ya existe) y `propose_move_agent` (escritura).

- **Crear es directo pero vacío.** Un departamento o agente nuevo no tiene instrucciones, skills ni carpetas extra, y el agente
  queda fuera del flujo. Hay un **enfriamiento** por llave (2 minutos por defecto, o sin enfriamiento) tras un **lote**
  (10 departamentos y 30 agentes seguidos por defecto, ajustable). Un departamento también se detiene en 100 agentes creados
  así, salvo que quites el enfriamiento.
- **Todo lo que guía a un agente es una propuesta.** Instrucciones, skills (solo un `SKILL.md`), orden del flujo, el modelo y nivel de un agente existente y mover un
  agente esperan en **Tareas → Cambios propuestos**: ves el texto completo y pulsas Aplicar o Rechazar. Si el destino cambió,
  Aplicar lo rechaza por obsoleto. Una llave puede tener 20 propuestas pendientes.
- **El modelo y el nivel se comprueban, nunca se sustituyen.** Un modelo que no seleccionaste en Ajustes, que el cliente del proveedor no lista, o un nivel
  que el modelo no ofrece se rechaza diciendo qué se permite; nada se cambia en silencio. Si no se puede consultar al cliente, la respuesta dice que no se verificó.
- **Nunca disponible:** asignar carpetas, aprobaciones o reglas de archivos, MCPs y secretos, rutas de proveedores, borrar,
  el modelo por defecto de la app, el proveedor de un agente existente, llaves, iniciar o detener flujos.

## Instalar

El soporte de actualizaciones de escritorio está en preparación. Las actualizaciones automáticas requieren una clave de firma configurada y una versión firmada. Mientras tanto, descarga los instaladores desde [Releases](https://github.com/Sheansuke/sheansuke-agents/releases). Consulta la [configuración de firmas](scripts/UPDATER.md) si mantienes el proyecto.

No necesitas Node.js, npm ni Rust para usar la app. Eso es solo para [desarrolladores](#para-desarrolladores).

### 1. Instala un programa de proveedor e inicia sesión

Necesitas al menos uno de estos instalado **y con sesión iniciada** (sigue las instrucciones de cada proveedor para
instalarlos). Compruébalos en una terminal:

| Proveedor | Comprobar | Iniciar sesión |
| --- | --- | --- |
| Claude Code | `claude --version` | ejecuta `claude` una vez e inicia sesión |
| Codex | `codex --version` | pulsa **Iniciar sesión** en Ajustes › Proveedores › Codex (la app guarda su propia sesión de Codex; nunca usa la de tu terminal en `~/.codex`) |
| Antigravity | `agy --version` | ejecuta `agy` e inicia sesión, o pulsa **Iniciar sesión** en Ajustes › Proveedores › Antigravity |

La app los necesita en el `PATH`; si no encuentra uno, indica su ruta completa en Ajustes › Proveedores.

### 2. Descarga la app

Ve a la página de [**Releases**](https://github.com/Sheansuke/sheansuke-agents/releases) de este repositorio y descarga el archivo de tu sistema:

| Sistema | Archivo | Estado |
| --- | --- | --- |
| Windows 10/11 (64 bits) | `Sheansuke Agents_<versión>_x64-setup.exe` | **Verificado** |
| macOS (solo Apple Silicon) | `Sheansuke Agents_<versión>_aarch64.dmg` | **Verificado** (sin firmar ni notarizar) |
| Linux | `.AppImage` / `.deb` | Próximamente; aún sin compilar ni verificar |

Cada versión incluye la suma SHA-256 de los archivos para que verifiques tu descarga.

### 3. Windows: instalar y abrir

1. Ejecuta el instalador. **No está firmado**, así que SmartScreen muestra «Windows protegió su PC». Elige
   **Más información › Ejecutar de todas formas**, solo si lo descargaste de la página de Releases de este repositorio.
2. Windows necesita el **WebView2 Runtime** (incluido en Windows 11).
3. Abre **Sheansuke Agents** y sigue los [Primeros pasos](#primeros-pasos).

**macOS:** la app **no está firmada ni notarizada**, así que Gatekeeper puede avisar de que no se puede verificar. Abre el `.dmg`, arrastra la
app a Aplicaciones, haz clic derecho sobre ella y elige **Abrir** (o permítela en Ajustes del Sistema › Privacidad y seguridad), solo si la
descargaste de la página de Releases de este repositorio.


## Primeros pasos

1. Abre **Ajustes › Proveedores** y activa los proveedores que uses. Comprueba que se detecte su sesión.
2. Crea un **departamento** y añade agentes: elige un proveedor, un nombre y, si quieres, un modelo e instrucciones.
3. Saluda: escribe `@nombre hola` en el chat general, o abre un chat privado con un agente. Empieza en modo **simulado** para
   probar sin gastar cupo y luego pasa al modo **real**.
4. Prueba `#` para referenciar un archivo, o adjunta uno con **+**.
5. Añade un **coordinador**, describe una tarea, revisa el plan que propone y apruébalo para iniciar un flujo. Aprueba o
   rechaza las tarjetas que aparecen cuando los agentes quieren salir de las carpetas del departamento.

## Cómo funciona

```mermaid
flowchart LR
  UI["Interfaz React<br/>(ventana de escritorio o navegador)"] -- "IPC o HTTP local" --> Engine["Motor en Rust<br/>ejecuciones, aprobaciones, archivos, flujos"]
  Engine -- "stdin/stdout" --> Claude["claude"]
  Engine -- "app-server / exec" --> Codex["codex"]
  Engine -- "agy acp" --> Agy["agy"]
  Claude & Codex & Agy -- "MCP (local, token por turno)" --> Gate["Herramientas de archivos y flujos<br/>+ aprobaciones + registro"]
  Gate --> Folders[("Carpetas del departamento")]
```

El motor en Rust es la única fuente de verdad de las ejecuciones, aprobaciones y archivos; la app de escritorio y el modo
web local usan el mismo motor. Los agentes llegan a los archivos solo por las herramientas del motor, que hacen cumplir
las carpetas del departamento, piden aprobación cuando hace falta, guardan una papelera y registran cada cambio. Tus datos
viven en `%USERPROFILE%\.sheansukeagents` (ver las [preguntas frecuentes](docs/FAQ.es.md)).

### Un turno de agente en vivo

```mermaid
sequenceDiagram
  autonumber
  actor User as Usuario
  participant UI as Interfaz React
  participant Engine as Motor local en Rust
  participant Store as SQLite y carpetas de agentes
  participant Client as Cliente/runtime del proveedor
  participant Model as Servicio del proveedor u Ollama local
  participant Gate as Herramientas MCP locales por turno
  participant Approval as Interfaz de aprobación

  User->>UI: Envía un mensaje o aprueba un plan
  UI->>Engine: Envía el turno (IPC o HTTP local)
  Engine->>Store: Lee el perfil del agente y el contexto guardado
  Store-->>Engine: Instrucciones, Skills, guardrails y ajustes
  Engine->>Client: Inicia el cliente configurado con el contexto del turno
  Client->>Model: Envía la petición con la sesión del proveedor del usuario
  opt El agente solicita una herramienta de la app
    Model-->>Client: Solicitud de herramienta
    Client->>Gate: Llama una herramienta MCP local para este turno
    Gate->>Engine: Valida el token y la operación solicitada
    Engine->>Approval: Pide aprobación si la operación la requiere
    Approval-->>Engine: Decisión del usuario (cuando hace falta)
    Engine-->>Gate: Resultado o rechazo de la herramienta
    Gate-->>Client: Devuelve el resultado
    Client->>Model: Continúa la conversación con el proveedor
  end
  Model-->>Client: Datos de respuesta
  Client-->>Engine: Transmite la salida/eventos disponibles e informa el fin
  Engine->>Store: Guarda el chat/detalles de ejecución y el estado del flujo si aplica
  Engine-->>UI: Devuelve la respuesta por la API local
  opt El turno pertenece a un flujo activo
    loop Mientras el flujo siga activo
      UI->>Engine: Actualiza periódicamente el estado del flujo
      Engine-->>UI: Pasos, aprobaciones y resultados actuales
    end
  end
  UI-->>User: Muestra la respuesta y el progreso
```

El motor en Rust coordina la ejecución; el cliente instalado del proveedor se comunica con el modelo. El coordinador
es un rol de agente que se ejecuta mediante un cliente proveedor, mientras el motor controla el estado del flujo e
inicia los pasos del plan. Para proveedores en la nube, el cliente usa la sesión del usuario. Ollama se ejecuta
localmente. Cuando un agente llama herramientas de la app, el cliente del proveedor usa un endpoint MCP distinto para
ese turno y el motor aplica sus reglas de archivos y aprobación. Esto es distinto del MCP entrante (otras herramientas
envían trabajo a Sheansuke) y del relay para los servidores MCP que configura el usuario. La interfaz actualiza
periódicamente el estado del flujo; no es una conexión persistente del proveedor. Consulta el [mapa de módulos](modules/README.md)
para ver las responsabilidades de cada parte del motor.

## Proveedores compatibles

| Proveedor | Estado |
| --- | --- |
| Claude Code | Funciona; chat, flujos y coordinador probados por el autor. También se probaron los adjuntos de imágenes y documentos en la app |
| Codex | Funciona; chat, flujos y coordinador probados por el autor. También se probaron los adjuntos de imágenes y documentos en la app |
| Antigravity (`agy`) | Funciona con Agent Client Protocol; el autor probó chat, flujos, imágenes, coordinador, tarjetas de permisos, Detener e inicio de sesión en la app |
| Cursor, Grok, OpenCode | Aún no disponibles |

## Informar de un error

Usa el botón redondo del insecto en la app, o **Ajustes › General › Ayuda**. Prepara un bloque de diagnóstico (versión,
sistema, versiones de los programas, últimos errores) y te lo muestra completo. Intentamos quitar claves, tokens, correos, tu
nombre y rutas de carpetas, pero es un esfuerzo razonable: léelo antes de enviarlo. Nada se envía solo: pulsas **Copiar
informe** y luego **Abrir formulario** para ir al [formulario público](https://sheansuke.notion.site/430c8c6daf9d81929ca5dc577c75a1d6)
y pegas el bloque en la Descripción. Al proyecto solo llega lo que envías.

Para informar de una **vulnerabilidad** no uses ese formulario: consulta [SECURITY.es.md](SECURITY.es.md) (aviso privado).

## Documentación

- [Preguntas frecuentes](docs/FAQ.es.md) · [FAQ](docs/FAQ.md)
- [Términos de uso](docs/TERMS.es.md) · [Terms of Use](docs/TERMS.md) (borradores pendientes de revisión legal)
- [NOTICE](NOTICE) · [Avisos de terceros](THIRD-PARTY-NOTICES.md)

## Para desarrolladores

Todo lo siguiente es para quien quiera ejecutar o compilar el código. Si solo quieres usar la app, [instálala](#instalar) desde Releases.

### Modo web local

Necesita Node.js, pnpm o npm, y Rust (estable, edición 2024). Desde la raíz del proyecto:

```powershell
npm ci --ignore-scripts --no-audit --no-fund
npm run build
cargo run
```

El programa abre tu navegador en `http://127.0.0.1:4380/?token=…`. El código cambia en cada inicio: usa el enlace que abre o
imprime (con `SHEANSUKE_NO_BROWSER=1` no abre el navegador). Solo ese enlace funciona; otros programas de tu computadora no
pueden usar la API. El servidor escucha solo en `127.0.0.1`.

### Compilar el instalador tú mismo

```powershell
npm ci --ignore-scripts --no-audit --no-fund
pnpm build:windows        # instalador NSIS en src-tauri/target/release/bundle/nsis/
pnpm build:web            # servidor y archivos web en dist-web/<plataforma>-<arquitectura>/ (se inicia con iniciar.bat / iniciar.sh)
```

`pnpm build:mac` y `pnpm build:linux` existen pero **no se han verificado**; cada comando debe ejecutarse en su propia
plataforma. Para desarrollar el escritorio usa `npm run desktop:dev`.

## Contribuir

Las contribuciones son bienvenidas. Abre un issue (o envía un informe de error) antes de un cambio grande y mantén los pull
requests pequeños. Al contribuir aceptas que tu contribución se licencia bajo la Licencia Apache 2.0 (sección 5 de la Licencia).

### Ejecutar la prueba de Git en el navegador

Ejecuta npm ci, npm run build, cargo build --locked, npx playwright install chromium y, al final, npm run test:e2e.
La prueba inicia el motor con un perfil temporal y crea un repositorio Git temporal fuera del checkout. Las peticiones a
proveedores y al chat se simulan o bloquean; no usa cuentas reales ni lee archivos .env del proyecto.

## Licencia

Sheansuke Agents es de código abierto bajo la [Licencia Apache 2.0](LICENSE). Copyright 2026 Jean Suero (Sheansuke).
Si lo redistribuyes, o una obra basada en él, conserva la licencia y el archivo [NOTICE](NOTICE) con el crédito del autor.
El nombre «Sheansuke» y el logotipo no están licenciados para respaldar otras versiones. Los componentes de terceros y sus
licencias están en [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md). Ver también los [términos de uso](docs/TERMS.es.md) y las
[preguntas frecuentes](docs/FAQ.es.md) (en inglés: [Terms](docs/TERMS.md), [FAQ](docs/FAQ.md)); ambos son borradores
pendientes de revisión legal.

<p align="right"><a href="#top">Volver arriba</a></p>
