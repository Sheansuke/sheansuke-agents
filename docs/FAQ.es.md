# Preguntas frecuentes

[English](FAQ.md)

> Respuestas breves para quienes prueban la app. Lo relativo a términos legales está marcado como *Revisar* hasta que un abogado lo revise. Si hay diferencias con la versión en inglés, vale la versión en inglés.

## ¿Qué es Sheansuke Agents?

Una app de escritorio (y un modo web local) donde manejas un pequeño equipo de agentes de IA para programar como un «departamento»: chats privados, chats grupales, flujos donde los agentes trabajan en orden, un coordinador que propone planes, aprobaciones de archivos y una oficina en pixel art. Maneja los programas oficiales de Claude Code, Codex y Antigravity que ya tienes; no incluye ningún modelo.

## ¿Puedo usar mi propia suscripción de Claude, Codex o Antigravity?

**Sí: ese es el punto.** La app no tiene modelos propios ni vende acceso a IA. Maneja en tu computadora los programas oficiales de Claude Code, Codex y Antigravity, con sesión iniciada con **tus propias cuentas**, así que tus agentes usan los planes que ya pagas. Cada usuario es responsable de sus cuentas, de los límites de su plan y de cumplir los términos y políticas de cada proveedor. Los proveedores pueden limitar, cambiar o prohibir el uso automatizado o de terceros de sus productos, y el proyecto no puede prometer que no lo harán. Ver [TERMS.es.md](TERMS.es.md).

## ¿Dónde están mis datos?

En tu computadora, en tu carpeta de usuario:

- `%USERPROFILE%\.sheansukeagents\` en Windows (`~/.sheansukeagents/` en macOS y Linux): la base de datos con chats, ajustes y aprobaciones; una carpeta por departamento (`resources/`, `outputs/`, skills); las carpetas de los agentes; la papelera de agentes y archivos borrados; los registros de actividad de archivos; la caché de imágenes reducidas; y la carpeta de Codex propia de la app.
- Las **carpetas asignadas** de un departamento se quedan donde están; la app solo recibe acceso a ellas.
- En el modo web, una carpeta `.sheansuke` junto a donde lo inicias guarda archivos de ejecuciones y carpetas temporales de chat.
- Preferencias como idioma, tema y notificaciones viven en el almacenamiento del navegador o de la app.

Los secretos de los servidores MCP se protegen con DPAPI de Windows para tu usuario. En macOS y Linux **no están cifrados**: se guardan como texto en `~/.sheansukeagents/mcp-servers.json`, legible solo por tu usuario (modo 0600) pero sin protección frente a lo que se ejecute como tú o lea tus copias de seguridad (una limitación conocida). Consulta [SECURITY.es.md](../SECURITY.es.md).

## ¿Envía datos a algún lado?

El proyecto no recopila nada: sin cuentas, análisis ni telemetría. Lo que sale de tu computadora es lo que los programas de los proveedores envían a sus propios servicios (tus mensajes, archivos adjuntos y el texto extraído de documentos, además de rutas de archivos) y lo que reciba cualquier servidor MCP por HTTP que añadas. El modo web local escucha solo en `127.0.0.1` y necesita un enlace secreto que cambia en cada inicio. Ver [TERMS.es.md](TERMS.es.md).

## ¿Cómo funcionan los inicios de sesión de los proveedores?

La app nunca pide claves de API y quita las variables de API de los programas que lanza. Inicias sesión con los programas oficiales (o usas **Iniciar sesión** en Ajustes › Proveedores para Antigravity); la app no guarda contraseñas de proveedores. Dos detalles:

- **Codex:** en el modo predeterminado la app copia tu `auth.json` de Codex a su propia carpeta de Codex y devuelve a la tuya el inicio de sesión renovado. Un modo de «sesión propia» mantiene un inicio de sesión aparte.
- **Antigravity:** el código que pegas en el inicio de sesión de la app va directo a `agy` y la app no lo guarda ni lo registra.

## ¿Qué pueden hacer los agentes con mis archivos?

Dentro de la carpeta del departamento y de las carpetas que asignaste pueden leer y escribir; todo lo que esté fuera, los archivos sensibles (claves, `.env`) y los enlaces a otros lugares piden tu aprobación en una tarjeta. La ejecución de shell propia de Antigravity está bloqueada; para proponer un comando no interactivo, debe usar `run_command` de la app, que pide aprobación en una tarjeta. Lo borrado va a una papelera de la que puedes restaurar. Las herramientas de archivos propias de Antigravity dentro de su espacio de trabajo no pasan por la papelera ni el registro de actividad de la app. Haz copias de seguridad.

## ¿Cómo deshago lo que hizo un agente?

Un deshacer de un clic para un turno o flujo completo está **planeado pero aún no construido**. Hoy: restaura archivos borrados desde la papelera y usa el registro de actividad de archivos (guarda la versión anterior de los archivos que reemplaza, hasta 50 MB). Haz copias de seguridad de tus carpetas.

## ¿Cómo informo de un error?

Pulsa el botón redondo del insecto, o **Informar de un error** en Ajustes. Prepara un bloque de diagnóstico y te lo muestra completo; pulsa **Copiar informe**, luego **Abrir formulario**, y pega el bloque en la Descripción. Nada se envía solo. El bloque nunca incluye contenido de chats, e intentamos quitar claves, tu nombre de usuario y rutas de carpetas, pero es un esfuerzo razonable: revísalo antes de enviarlo. Para una vulnerabilidad de seguridad no uses el formulario: consulta [SECURITY.es.md](../SECURITY.es.md).

## ¿Puedo donar?

Las donaciones son voluntarias. No dan soporte, prioridad, derechos ni garantía, y no cambian la licencia. *Revisar.*

## ¿Con qué licencia se publica?

Licencia Apache 2.0: puedes usarla, copiarla, modificarla y distribuirla, también comercialmente, siempre que conserves la licencia y el [NOTICE](../NOTICE) (con el crédito del autor). El software se entrega sin garantía. El nombre y el logotipo no están licenciados para respaldar otras versiones. Los componentes de terceros están en [THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md). *Revisar.*

## ¿Cómo contacto al autor?

Jean Suero (Sheansuke): Discord `sheansuke`, GitHub <https://github.com/sheansuke>, X <https://x.com/Sheansuke>, correo <sheansuke@gmail.com>. Para errores, usa **Informar de un error** para que el informe llegue con el diagnóstico.
