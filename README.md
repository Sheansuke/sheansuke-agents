# Sheansuke Agents · MVP 0

Orquestador local de demostración: Rust/Axum/Tokio, React/TypeScript/Vite.
No necesita Notion ni Roblox Studio. No modifica la escena ni otras carpetas.
Datos y entregables locales en .sheansuke/runs (ignorados en Git).
No se reintentan llamadas a agentes automáticamente. Si se cierra el motor
durante una ejecución, esta aparecerá como interrumpida; las propuestas listas
se pueden aprobar tras volver a abrirlo. La demo guarda estado en JSON.

> Estado: MVP en desarrollo activo. Las funciones descritas aquí pueden cambiar
> y no todas están verificadas fuera del equipo de desarrollo.

## Compilar distribuciones

Instala Node.js, pnpm, Rust y los requisitos de Tauri para la plataforma.
Ejecuta `pnpm install --frozen-lockfile` desde la raíz y después:

| Comando | Resultado |
| --- | --- |
| `pnpm run build:mac` | Aplicación de escritorio en `.dmg` (macOS). |
| `pnpm run build:linux` | Paquete de escritorio `.deb` (Linux). |
| `pnpm run build:windows` | Instalador de escritorio NSIS `.exe` (Windows). |
| `pnpm run build:web` | Servidor y archivos web en `dist-web/<plataforma>-<arquitectura>/`. |

Cada comando se ejecuta en el sistema de destino; no configura compilación
cruzada. El resultado depende de la arquitectura del equipo y de las herramientas
nativas instaladas. Los instaladores de escritorio quedan en
`src-tauri/target/release/bundle/`. La firma y notarización no están configuradas.

Para distribuir la versión web, comprime la carpeta generada completa. En el
equipo de destino, descomprímela en una ubicación donde se pueda escribir y
ejecuta `iniciar.sh` (macOS/Linux) o `iniciar.bat` (Windows); el navegador
se abre solo con un enlace que lleva un código nuevo en cada inicio. La carpeta contiene datos de ejecución locales.
El modo real requiere los clientes oficiales instalados y autenticados.
La compatibilidad de los paquetes debe verificarse en cada sistema de destino.

## Requisitos

- Windows 10/11 con WebView2 Runtime (para la app de escritorio).
- Rust estable con Cargo (edición 2024).
- Node.js y npm.
- Opcional, para el modo real: los clientes oficiales de Codex y Claude Code
  autenticados y disponibles en el PATH.

Compilación rápida (web local): `npm ci`, `npm run build` y `cargo run`
(detalles abajo en «Web local para desarrollo»).

## Aplicación de escritorio (Windows)

Abre `src-tauri/target/release/sheansuke-agents-desktop.exe` con doble clic,
conservando la carpeta `demo` que está junto al ejecutable. También se puede
generar un instalador con `npm run desktop:build`; el instalador queda en
`src-tauri/target/release/bundle/nsis/`. Se necesita WebView2 Runtime.
La ventana incorpora el motor mediante IPC y no inicia el servidor HTTP.

La app guarda su brief de trabajo, MCP de demostración y ejecuciones en
`%LOCALAPPDATA%/com.sheansuke.agents/`. La primera vez copia los archivos de
`demo`; no sobrescribe el brief existente. El historial de escritorio es
independiente del historial web en `.sheansuke/runs`. El plan se crea en
`%LOCALAPPDATA%/com.sheansuke.agents/.sheansuke/runs/<id>/artifacts/plan.md`
únicamente tras aprobar. El departamento es opcional y la lista mantiene los controles.
Evita abrir más de una instancia: el motor de escritorio bloquea la segunda.

Para desarrollar escritorio, instala las dependencias con `npm install` y ejecuta
`npm run desktop:dev`. Tauri inicia Vite en `127.0.0.1:5173` automáticamente;
los cambios de React y CSS se actualizan en la ventana sin reconstruir `dist`.
Si el puerto está ocupado, libera el 5173 antes de iniciar. Para cambios en Rust,
reinicia el comando si Tauri no detecta el archivo compartido. La compilación de
producción sigue disponible con `npm run desktop:build`.
El modo real necesita los clientes oficiales autenticados y disponibles en el
PATH de Windows; consume cupo y no usa claves de API como alternativa.

## Language / Idioma

Open **Settings** in the app header to switch between English and Spanish. The
selection is stored locally and applies to interface labels and simulated replies.
In live direct chat, agents are instructed to answer in the language of the
user’s latest message unless asked otherwise. The existing brief workflow still
uses the interface language. Existing messages and saved plans are not translated.
Desktop and the local web app store preferences separately.

Abre **Configuración** en la cabecera para cambiar entre inglés y español. La
preferencia se guarda localmente y se aplica a la interfaz y las respuestas
simuladas. En el chat real, se indica a los agentes que respondan en el idioma
del último mensaje del usuario, salvo que se les pida otro. El flujo existente
del brief sigue usando el idioma de la interfaz. Los mensajes y planes guardados
no se traducen; escritorio y web guardan sus preferencias por separado.

## Departamento y chat

El departamento muestra los agentes seleccionados para las próximas ejecuciones.
Abre las opciones de un agente con clic derecho o el botón de su nombre para
escribirle o removerlo; puedes agregarlo de nuevo. Removerlo no modifica una
ejecución anterior. Con ambos agentes se mantiene el orden Codex → Claude;
con uno solo, su resultado queda pendiente de aprobación antes de crear el plan.
El orden libre y la configuración de instrucciones y skills aún no existen.
En el menú de cada agente puedes elegir su modelo predeterminado o mantener el
del cliente. Los modelos se consultan en los clientes locales; son catálogos,
no una garantía de acceso del plan. Se pueden actualizar desde el menú. El
modelo seleccionado se registra en las nuevas ejecuciones y se aplica mediante
la opción `--model` del cliente, sin cambiar la configuración oficial.

Para usar otro modelo solo en un mensaje, escribe o selecciona `@codex` o
`@claude` y escoge un modelo en la lista que aparece después del espacio. Si
continúas escribiendo sin elegir uno se usa el modelo predeterminado del agente.
La selección temporal solo afecta a ese mensaje. Tras elegir un modelo,
puedes elegir un nivel de razonamiento para ese mensaje entre los anunciados
por el cliente. Si no eliges uno, se usa el predeterminado. Antes de una
consulta real se vuelve a comprobar que el modelo admita el nivel elegido. Si un modelo no está disponible,
el cliente devuelve un error y la app no lo sustituye automáticamente.

En el chat escribe `@codex` o `@claude` y un mensaje. La mención se completa
con los agentes presentes en el departamento. El modo simulado responde con un
mensaje de prueba sin llamar a los clientes. El modo real usa las sesiones
oficiales y puede consumir cupo; no usa claves API como alternativa. El chat
es de texto y no concede herramientas para modificar archivos. Su historial es
independiente por agente y modo, limitado y solo vive en la sesión de la ventana.
Una respuesta fallida no se reintenta automáticamente. Las conversaciones no
se comparten con el flujo del brief ni lo aprueban automáticamente.

## Web local para desarrollo



Desde la raíz del proyecto:

```powershell
npm ci --ignore-scripts --no-audit --no-fund
npm run build
cargo run
```

Se abre solo en el navegador con un enlace que lleva un código nuevo en cada inicio (`http://127.0.0.1:4380/?token=…`); si no se abre, copia ese enlace de la ventana de comandos. Una pestaña de una ejecución anterior avisa de que hay que usar el enlace nuevo. Con `SHEANSUKE_NO_BROWSER=1` no se abre el navegador. Primero prueba el modo simulado. El modo real
usa los clientes locales ya autenticados de Codex, Claude Code y Antigravity (tus propias
suscripciones); cuenta contra los cupos de sus planes. La app no pide ni guarda claves de API
y elimina las variables de API de los procesos hijos. Una excepción que conviene conocer: en el modo
compartido de Codex la app copia tu `auth.json` de Codex a su propia carpeta de Codex y devuelve a
la tuya el inicio de sesión renovado (el modo de «sesión propia» no copia nada). La demo usa el modelo predeterminado de cada
cliente; todavía no incluye un selector ni certifica modelos específicos.
El MCP local solo describe la carpeta sintética. No usa MCP productivos.
El flujo produce texto; solo el motor escribe el archivo tras la aprobación.
No apunta a proyectos, documentos o servicios reales. No expongas el puerto
fuera de tu máquina. Para detenerlo, Ctrl+C.

## Prueba de aceptación

1. Inicia una ejecución. El brief leído es demo/brief.md.
2. Revisa el análisis y la propuesta. Todavía no existe artifacts/plan.md.
3. Recarga la página, vuelve a abrir la ejecución y aprueba.
4. Comprueba que aparece artifacts/plan.md dentro de la ejecución.
5. Repite en modo real para probar el traspaso Codex → Claude y el MCP local.

Fuera de alcance: múltiples proyectos, Notion, Roblox Studio, API de edición
libre, sincronización entre equipos y memoria autónoma.


## Your own subscriptions / Tus propias suscripciones

**English.** Sheansuke Agents has no models of its own and sells no AI access. It drives the official
Claude Code, Codex and Antigravity programs on your computer, signed in with **your own accounts**, so your
agents run on the plans you already pay for. Each user is responsible for their own accounts, plan limits and
for following each provider's terms; providers may limit, change or forbid automated or third-party use of
their products, and the project cannot promise they will not. See the [FAQ](docs/FAQ.md) and the
[Terms of Use](docs/TERMS.md).

**Español.** Sheansuke Agents no tiene modelos propios ni vende acceso a IA. Maneja en tu computadora los
programas oficiales de Claude Code, Codex y Antigravity, con sesión iniciada con **tus propias cuentas**, así
que tus agentes usan los planes que ya pagas. Cada usuario es responsable de sus cuentas, de los límites de su
plan y de cumplir los términos de cada proveedor; los proveedores pueden limitar, cambiar o prohibir el uso
automatizado o de terceros de sus productos, y el proyecto no puede prometer que no lo harán. Ver las
[preguntas frecuentes](docs/FAQ.es.md) y los [términos de uso](docs/TERMS.es.md).

## License

Sheansuke Agents is open source under the [Apache License 2.0](LICENSE). Copyright 2026 Jean Suero (Sheansuke).
If you redistribute it or a work based on it, keep the license and the [NOTICE](NOTICE) file with the
author's credit. The name "Sheansuke" and the logo are not licensed for endorsing other versions.
Third-party components and their licenses are listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
See also the [Terms of Use](docs/TERMS.md) and the [FAQ](docs/FAQ.md) (Spanish: [términos](docs/TERMS.es.md), [preguntas frecuentes](docs/FAQ.es.md)); both are drafts pending legal review.
