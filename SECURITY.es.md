# Seguridad

Sheansuke Agents es un proyecto en fase temprana (versión 0.1.0, "MVP en desarrollo activo"). **No** ha sido auditado y no tiene
ninguna certificación de seguridad. Esta página explica cómo avisar de un problema, qué protege y qué no protege la app, y cuáles
son los límites conocidos. English: [SECURITY.md](SECURITY.md).

## Cómo informar de una vulnerabilidad

Avísalo en **privado**, no en una incidencia pública ni en el formulario de errores de la app (ese formulario es público).

1. **Preferido:** el aviso privado de vulnerabilidades de GitHub, desde la pestaña **Security** del repositorio › **Report a
   vulnerability** (<https://github.com/Sheansuke/sheansuke-agents/security/advisories/new>).
2. **Si no:** escribe a <sheansuke@gmail.com> (el contacto publicado en [docs/TERMS.es.md](docs/TERMS.es.md)) con el asunto
   "Security: Sheansuke Agents".

Incluye la versión (Ajustes › Acerca de), tu sistema, lo que hiciste y lo que pasó. No adjuntes datos de otras personas ni claves
reales. Es un proyecto de una sola persona: intentaré responder en pocos días, pero no puedo prometer plazos ni recompensas.

## Versiones con soporte

Solo la última versión publicada y la rama `main` reciben correcciones. No hay ramas de soporte largo.

## Qué se ejecuta y dónde

- **Todo se ejecuta en tu computadora.** La app de escritorio (Tauri) y el modo web local usan el mismo motor en Rust. No hay
  servidor del proyecto ni cuentas.
- **Los servidores locales escuchan solo en el bucle local.** El modo web usa `127.0.0.1:4380`; su API exige un secreto distinto
  en cada arranque (viaja en el enlace que abre el programa) y rechaza peticiones con un `Origin` ajeno. Las herramientas de
  archivos de los agentes pasan por un segundo servidor en `127.0.0.1` y un puerto aleatorio, con un token propio de cada turno.
- **Sin telemetría (comprobado).** En la versión 0.1.0 la busqué en el código: las dependencias de Rust (`Cargo.toml`,
  `src-tauri/Cargo.toml`) no incluyen análisis, informes de fallos ni actualizador, la configuración de Tauri no tiene
  actualizador y su política de contenido solo permite conexiones locales, el código de la página solo llama a la API local, y el
  único cliente HTTP del motor (`reqwest`, en `modules/app-mcps/proxy.rs`) sirve para hablar con los servidores MCP HTTP que
  **tú** añades. Es una revisión del código, no una captura de red, y describe la app misma. Los programas de los proveedores que
  inicia tienen sus propias políticas.

## Modelo de permisos

- **Puerta de archivos.** Los agentes llegan a los archivos solo por las herramientas de la app. Dentro de la carpeta del
  departamento y de las carpetas que asignaste pueden leer y escribir. Lo que queda fuera, los archivos sensibles (claves,
  `.env`) y los enlaces a otros sitios esperan tu aprobación en una tarjeta. La ejecución de shell propia de Antigravity está
  bloqueada; para proponer un comando debe usar `run_command` de la app, que sigue las reglas de aprobación de abajo.
- **Comandos de shell de agentes (build de desarrollo).** Cada comando espera la aprobación de su texto completo y carpeta de
  trabajo; los permisos recordados se limitan a ese comando, carpeta, shell, sistema operativo, agente, departamento y tarea.
  Se ejecuta con los permisos de tu usuario y sin sandbox del sistema operativo: puede leer o modificar otros archivos a los que
  tengas acceso y usar la red. Los scripts del proyecto (por ejemplo, `npm run test`) pueden ejecutar código arbitrario. El
  proceso hijo recibe un entorno reducido con variables de runtime y carpetas temporales, sin credenciales de proveedores,
  tokens de la app ni opciones arbitrarias del proceso motor. El comando y una salida limitada se guardan en la base de datos
  local. Sus cambios no pasan por la puerta de archivos, el registro de actividad, la papelera ni Deshacer. La cancelación es
  de mejor esfuerzo; un proceso puede escapar de la limpieza de descendientes. La integración con proveedores reales y la
  ejecución en macOS aún no se han verificado para esta función.
- **Papelera.** Lo que se borra va a una papelera desde donde puedes restaurar, y la versión anterior de un archivo reemplazado se
  conserva (el registro de actividad guarda hasta 50 MB).
- **Deshacer.** Puedes ver y deshacer lo que un agente hizo con las herramientas de archivos de la app: una respuesta, un flujo
  completo o algunos pasos. Nada cambia sin una vista previa, y lo que Deshacer reemplaza va antes a la papelera. **Deshacer no
  cubre:** las llamadas a servidores MCP, los comandos de shell y las herramientas de archivos propias de un agente (Antigravity
  dentro de su espacio de trabajo), porque no pasan por el registro. Los archivos que cambiaste después del agente solo se tocan si
  los marcas. Haz copias de seguridad.
- **Servidores MCP que añades** se ejecutan con los permisos de tu usuario (uno stdio es un programa en tu computadora; uno HTTP
  recibe lo que el agente le envía). Por defecto una herramienta que el servidor no marca como de solo lectura pide aprobación; puedes
  poner un servidor en "permitir", que lo omite. Añade solo servidores de confianza.

## Datos que pueden salir de tu computadora

- **Peticiones a los proveedores.** Claude Code, Codex y Antigravity se inician con **tus propias** cuentas. Lo que escribes, los
  archivos que adjuntas, el texto extraído de documentos y las rutas de archivos van a los servicios de esos proveedores, bajo sus
  términos. La app nunca pide claves de API y quita las variables de API de los programas que inicia. En Codex, la app guarda su propia
  sesión en su carpeta de Codex (Ajustes › Proveedores › Codex › Iniciar sesión); nunca lee, copia ni modifica tu `~/.codex/auth.json`.
- **Servidores MCP HTTP** que configuras reciben las peticiones que los agentes les hacen, con las cabeceras que definiste. Los endpoints remotos requieren HTTPS; HTTP sin cifrar solo se acepta para localhost o una IP de loopback, para no enviar las cabeceras configuradas en texto claro por la red.
- **La app nunca envía el informe de errores.** El botón prepara un texto (versión, sistema, versiones de los programas de agentes,
  últimos errores), te lo muestra **completo** y solo lo copia o abre el formulario público cuando pulsas los botones. La app
  intenta quitar claves, tokens, correos, tu nombre y rutas de carpetas, pero es un esfuerzo razonable, no una garantía: léelo antes
  de pegarlo y nunca pongas una vulnerabilidad en ese formulario.

## Los instaladores no están firmados

El instalador de Windows no está firmado (SmartScreen avisará) y la app de macOS no está firmada ni notarizada (Gatekeeper puede
decir que no se puede verificar). Descarga solo desde las versiones publicadas de este repositorio y compara el archivo con lo que
indica la página de la versión. Windows es la plataforma más probada; macOS y Linux han tenido menos pruebas.

## Límites conocidos

- **Secretos MCP en macOS y Linux.** Los valores de entorno y de cabeceras de los servidores MCP se protegen con DPAPI en Windows.
  En macOS y Linux se guardan como texto en `~/.sheansukeagents/mcp-servers.json`, protegidos solo por los permisos del archivo
  (modo 0600 desde que se crea, y se ajusta al arrancar si una versión anterior lo dejó más abierto). Cualquiera que pueda leer los
  archivos de tu usuario (una copia de seguridad, otro programa que ejecutes, un administrador) puede leerlos. Se estudia usar el
  llavero del sistema.
- **La app no pone un sandbox a Codex ni a Antigravity.** Pide a Codex un sandbox de solo lectura, sin aprobaciones y sin
  herramientas propias, y le da sus herramientas de archivos por la app; Claude Code se inicia con una lista de herramientas
  restringida. Son opciones que los programas de los proveedores deben respetar. La app no añade un sandbox del sistema operativo,
  así que un fallo o cambio en un programa de proveedor podría saltárselas. Antigravity tiene herramientas de archivos propias
  dentro de su espacio de trabajo que no pasan por la papelera ni el registro de la app.
- **Inyección de instrucciones.** Un archivo o página que lee un agente puede traer instrucciones. Las tarjetas de aprobación y la
  puerta de archivos limitan lo que puede hacer, pero no deciden por ti qué es seguro.
- **Sin auditoría ni certificación.** Trátala como una versión de prueba y haz copias de seguridad de las carpetas que das a los
  agentes.
