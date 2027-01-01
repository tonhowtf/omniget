<p align="center">
  <a href="https://getomniget.com"><img src="assets/readme/hero.webp" alt="OmniGet: pega un enlace y quédate con el archivo. Loop, la mascota, atrapa una descarga en una carpeta junto a la ventana de la aplicación" width="100%" /></a>
</p>

<p align="center">
  <b>Un gestor de descargas gratuito y de código abierto para Windows, macOS y Linux.</b><br/>
  Vídeos, música, galerías, torrents y los cursos que compraste, desde <a href="https://getomniget.com/facts">más de 1.000 sitios</a>. Tu agente de programación también puede usarlo.
</p>

<p align="center">
  <a href="https://getomniget.com/download"><img src="https://img.shields.io/badge/Descargar_OmniGet-F28500?style=for-the-badge" alt="Descargar OmniGet" height="38" /></a>
</p>

<p align="center">
  <sub>Windows · macOS · Linux &nbsp;|&nbsp; Sin cuenta, sin anuncios, sin telemetría &nbsp;|&nbsp; GPL-3.0</sub>
</p>

<p align="center">
  <a href="README.md">English</a>
  · <b>Español</b>
  · <a href="README.ja.md">日本語</a>
  · <a href="README.pt-BR.md">Português (Brasil)</a>
  · <a href="README.ru.md">Русский</a>
  · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <sub>PATROCINADOR</sub><br/>
  <a href="https://www.swiftproxy.net/?ref=omniget"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/swiftproxy-dark.png" /><img src="assets/readme/swiftproxy.png" alt="Swiftproxy" height="48" /></picture></a><br/>
  <sub>Proxies residenciales para extraer datos de la web y automatizar el navegador. Prueba gratuita y un 10 % de descuento con el código <b>PROXY90</b>.</sub>
</p>

<p align="center">
  <img src="assets/readme/download.webp" alt="Grabación de la aplicación: se pega un enlace, aparece la ficha del vídeo, se elige 1080p y la descarga termina" width="100%" /><br/>
  <sub>Big Buck Bunny en 1080p, del enlace al archivo terminado. Un número en la esquina indica dónde se aceleró la grabación.</sub>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/releases/latest"><img src="https://img.shields.io/github/v/release/tonhowtf/omniget?style=flat-square&color=F28500&label=release" alt="Última versión" /></a>
  <a href="https://github.com/tonhowtf/omniget/releases"><img src="https://img.shields.io/github/downloads/tonhowtf/omniget/total?style=flat-square&color=2AA845" alt="Descargas en GitHub" /></a>
  <a href="https://github.com/tonhowtf/omniget/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/tonhowtf/omniget/ci.yml?branch=main&style=flat-square&label=CI" alt="Estado de CI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2AA845?style=flat-square" alt="Licencia GPL-3.0" /></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/tonhowtf/omniget"><img src="https://api.scorecard.dev/projects/github.com/tonhowtf/omniget/badge?style=flat-square" alt="OpenSSF Scorecard" /></a>
  <a href="https://discord.gg/jgdxyPy7Vn"><img src="https://img.shields.io/badge/chat-community-5865F2?style=flat-square" alt="Chat de la comunidad" /></a>
</p>

<a id="the-downloader"></a>

## Pega un enlace. Quédate con el archivo.

- **Vídeo y audio** de YouTube, Reddit, Bilibili, Twitch, Vimeo y los demás sitios compatibles con [yt-dlp](https://github.com/yt-dlp/yt-dlp). Instagram, TikTok y X pueden pedir que inicies sesión. Hasta 4K, o audio en M4A, MP3, Opus, FLAC y WAV.
- **Los cursos que compraste** en Hotmart o Udemy, en orden, con subtítulos y documentos. Las lecciones con protección anticopia se marcan y se omiten.
- **Galerías, torrents y archivos.** Perfiles completos con gallery-dl, enlaces magnet, enlaces directos en partes paralelas y transmisiones en directo.
- **Una cola que sobrevive a un reinicio**, con reanudación, reintentos, límite de velocidad y reglas por sitio.

¿No tienes un enlace? Escribe unas palabras en la misma barra y busca. ¿Vienes de yt-dlp, JDownloader o 4K Video Downloader? [Mira las comparaciones, también donde OmniGet pierde](https://getomniget.com/benchmark) (en inglés).

### Una lista de reproducción completa de una vez

<p align="center">
  <img src="assets/readme/playlist.webp" alt="Grabación de la aplicación: se pega el enlace de una lista, se marcan las 17 películas y la cola avanza hasta el final" width="100%" /><br/>
  <sub>17 películas abiertas de Blender en 720p, descargadas con un solo enlace.</sub>
</p>

<a id="connect-in-one-minute"></a>

## Tu agente también descarga

<p align="center">
  <img src="assets/readme/agent.webp" alt="Grabación: se le piden tres películas a Claude Code y la cola de OmniGet descarga las tres" width="100%" /><br/>
  <sub>Una ejecución real. La terminal se redibujó a partir del registro de Claude Code; OmniGet es una grabación de pantalla.</sub>
</p>

Con OmniGet abierto, pega esta línea en Claude Code, Codex, Gemini CLI, Cursor o cualquier agente que ejecute comandos:

```text
Connect to OmniGet: run curl -s "http://127.0.0.1:47720/connect" and follow the steps.
```

OmniGet pasa al frente con el nombre de la herramienta y un código corto. **Comprueba que sea el mismo código que muestra tu agente** y haz clic en **Permitir**.

<a id="you-stay-in-control"></a>

El servidor MCP se ejecuta en tu computadora y rechaza las solicitudes de páginas web. Cada herramienta recibe su propio token y tú eliges qué puede usar: las descargas, el navegador integrado o las cuentas en las que iniciaste sesión. **Por ahora, las descargas iniciadas por un agente funcionan en macOS.**

<a id="what-your-agent-can-do"></a><a id="configure-it-by-hand"></a>

[Todo lo que puede hacer tu agente](https://getomniget.com/docs/mcp-server) · [Configurar a mano](https://getomniget.com/docs/mcp-client) · [Plugin de Claude Code](https://getomniget.com/docs/claude-plugin)

<a id="control-another-pc"></a>

## Tu otra computadora, a un clic

<table>
  <tr>
    <td width="50%"><img src="assets/readme/control-another-pc.webp" alt="La pantalla para controlar otra computadora, con tres equipos encontrados en la red" /></td>
    <td width="50%"><img src="assets/readme/projects-in-sync.webp" alt="La pestaña Proyectos, con carpetas iguales en dos computadoras" /></td>
  </tr>
</table>

Mira y usa otra computadora de tu red, con su sonido, sus archivos y todos sus monitores, y mantén el mismo proyecto en ambas. Las dos se comunican directamente: sin cuenta, sin servidor intermedio y sin límite de tiempo. Una computadora con Linux solo se puede controlar en una sesión X11. [Cómo funciona](https://getomniget.com/docs/control-another-pc)

<a id="the-canvas"></a>

## Un tablero para tus agentes

<p align="center">
  <img src="assets/readme/canvas.webp" alt="El Canvas con tres terminales de agentes: uno corrigió una prueba que fallaba, otro revisó la corrección y pidió otra prueba, y el tercero actualizó las notas" width="100%" />
</p>

Claude Code, Codex, Gemini CLI, OpenCode o un modelo local, uno al lado del otro. Traza un cable y dos agentes podrán hablar entre sí.

<a id="tools"></a>

También hay [pequeñas herramientas en la misma ventana](https://getomniget.com/docs/superpowers): conversor, subtítulos, captura de pantalla, PDF, música, lector y un limpiador que muestra su plan antes de actuar.

## Instalación

**[Descargar OmniGet](https://getomniget.com/download)** · [Guía de instalación](https://getomniget.com/docs/install) · [Solución de problemas](https://getomniget.com/docs/troubleshooting)

| Sistema | Archivo |
|---|---|
| **Windows 10 y 11 de 64 bits (x64)** | Ejecuta el instalador `.exe` o `.msi`, o extrae primero el `.zip` portátil. |
| **Windows 11 en Arm (arm64)** | Elige un archivo con `arm64` en el nombre. Estos archivos aún no están firmados. La aplicación no se actualiza sola ni avisa de nuevas versiones, así que consulta la página de descargas. |
| **macOS 10.15 o posterior** | Elige el `.dmg` para Apple Silicon o Intel, según tu Mac. Arrastra OmniGet a Aplicaciones. |
| **Linux x86_64** | Elige `.deb` para Debian o Ubuntu, `.rpm` para Fedora u openSUSE, o `.AppImage` para otras distribuciones. |

Antes de abrir el archivo, [compara su SHA-256](https://getomniget.com/docs/install#check-the-hash) con el valor que aparece junto a su nombre en la página de descargas. Si el actualizador muestra un [error de firma](https://getomniget.com/docs/troubleshooting#update-signature-error), detén la actualización.

Después de instalar, abre **Configuración → Avanzado → Motor de descarga (yt-dlp, FFmpeg)**. Haz clic en **Instalar** junto a cada herramienta que falte. FFmpeg une el vídeo y el audio.

<details>
<summary>Avisos al abrir por primera vez y antivirus</summary>

- **Windows** puede mostrar un aviso sobre el instalador x64, que aún no está firmado. Mantén la protección activada. Si el origen no está claro o el hash no coincide, no ejecutes el archivo.
- La aplicación para **macOS** está firmada con un Developer ID y notarizada por Apple. Si una copia aparece como [dañada](https://getomniget.com/docs/troubleshooting#macos-the-app-is-damaged), no la abras ni la modifiques. Descarga otro DMG para tu Mac y verifica su hash.
- El **AppImage de Linux** puede necesitar FUSE. En Debian o Ubuntu, prueba el `.deb` si aparece un error de libfuse.
- Las alertas del **antivirus** deben revisarse. Mantén la protección activada. Incluye el nombre de la detección y la versión del archivo cuando [pidas ayuda](SUPPORT.md).

</details>

¿Sigues con problemas? Lee la [guía de ayuda](SUPPORT.md) o pregunta en el [chat público](https://getomniget.com/contact#chat). Indica tu sistema, la versión de OmniGet y el error sin datos personales. No publiques cookies, tokens ni enlaces privados. [Informa de las vulnerabilidades en privado](SECURITY.md).

[Línea de comandos](https://getomniget.com/docs/cli) · [Compilar desde el código](CONTRIBUTING.md#setup) · [Preguntas frecuentes](https://getomniget.com/docs/faq)

## Canales oficiales

OmniGet se publica en estos lugares y en ningún otro:

| | |
|---|---|
| **Código fuente y versiones** | [github.com/tonhowtf/omniget](https://github.com/tonhowtf/omniget) |
| **Sitio web y descargas** | [getomniget.com](https://getomniget.com) |
| **Homebrew** | `tonhowtf/tap` |
| **Comunidad** | [getomniget.com/community](https://getomniget.com/community) |
| **Autor** | Antonio Leandro: [GitHub](https://github.com/tonhowtf) · [Instagram](https://www.instagram.com/tonhowtf/) · [X](https://x.com/tonhowtf) |

El identificador de la aplicación original es `wtf.tonho.omniget`, y todos los archivos oficiales coinciden con la lista SHA-256 de la [página de descargas](https://getomniget.com/download).

Los forks son legales bajo la GPL-3.0 y son bienvenidos, pero son proyectos independientes. Un sitio web, una página de tienda o un paquete que use el nombre OmniGet y te lleve a otro repositorio no es nuestro. Esto incluye el dominio `omniget.cn` y la dirección `OpenSelena/omniget`, que ahora abre un proyecto distinto. [getomniget.com/forks](https://getomniget.com/forks) explica cómo distinguirlos.

## Uso responsable

OmniGet descarga lo que tu propia sesión ya puede abrir. No elude el DRM, no rompe muros de pago ni comparte credenciales. Está pensado para copias personales y contenido que tienes derecho a conservar; tú eres responsable de respetar los derechos de autor y las condiciones de cada plataforma. Si representas a una plataforma, consulta [PLATFORM-OWNERS.md](PLATFORM-OWNERS.md).

## Contribuir

[Guía de contribución](CONTRIBUTING.md) · [Arquitectura](ARCHITECTURE.md) · [Gobernanza](GOVERNANCE.md) · [Obtener ayuda](SUPPORT.md) · [Política de seguridad](SECURITY.md) · [Código de conducta](CODE_OF_CONDUCT.md) · [Historial de cambios](CHANGELOG.md) · [Kit de prensa](MEDIA-KIT.md)

La interfaz la traducen voluntarios en [Hosted Weblate](https://hosted.weblate.org/engage/omniget/), que aloja OmniGet gratis como proyecto libre. Elige tu idioma y traduce desde el navegador.

<p align="center">
  <a href="https://hosted.weblate.org/engage/omniget/"><img src="https://hosted.weblate.org/widget/omniget/frontend-json/svg-badge.svg" alt="Estado de la traducción en Hosted Weblate" /></a>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/graphs/contributors"><img src="https://contrib.rocks/image?repo=tonhowtf/omniget&max=48" alt="Personas que contribuyeron a OmniGet" /></a>
</p>

## Política de firma de código

Firma de código gratuita proporcionada por [SignPath.io](https://about.signpath.io/), con certificado de [SignPath Foundation](https://signpath.org/).

- Autores y aprobadores: [Antonio Leandro](https://github.com/tonhowtf). Cada versión se aprueba a mano antes de firmarse.
- Revisores: el autor revisa los pull requests de los colaboradores antes de integrarlos.
- Los binarios firmados se compilan con GitHub Actions únicamente desde github.com/tonhowtf/omniget.
- Privacidad: consulta la [política de privacidad](https://getomniget.com/privacy). OmniGet busca actualizaciones al abrirse. No envía tus datos a otros sistemas a menos que se lo pidas.

## Créditos

Creado sobre [yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org/), [gallery-dl](https://github.com/mikf/gallery-dl), [aria2](https://aria2.github.io/), [librqbit](https://github.com/ikatson/rqbit), [grammers](https://github.com/Lonami/grammers), [whisper.cpp](https://github.com/ggml-org/whisper.cpp), [Tauri](https://tauri.app) y [Svelte](https://svelte.dev). La lista completa con licencias está en [THIRD_PARTY.md](THIRD_PARTY.md).

Con el apoyo de [Algolia DocSearch](https://docsearch.algolia.com) · [Codacy](https://www.codacy.com) · [Codecov](https://about.codecov.io) · [CodeRabbit](https://www.coderabbit.ai) · [DeepSource](https://deepsource.com) · [Greptile](https://www.greptile.com) · [Qodo](https://www.qodo.ai) · [SonarQube Cloud](https://www.sonarsource.com/products/sonarqube/cloud/) · [Sourcery](https://www.sourcery.ai) · [TestingBot](https://testingbot.com) · [VPSDime](https://vpsdime.com/?utm_source=omniget) · [Weblate](https://weblate.org).

Alojado por [Simafri](https://www.simafri.com/en/managed-vps/): la documentación y los servicios de la comunidad de OmniGet tienen su propio VPS gestionado y protegido, ofrecido al proyecto. Simafri se encarga de las copias de seguridad nocturnas, las actualizaciones del sistema y la supervisión.

[InstallBuilder](https://installbuilder.com/) dio al proyecto una licencia gratuita. Lo hemos probado en macOS; los instaladores oficiales se siguen creando con Tauri.

Combina con [nekodrop](https://github.com/zheznanohana/nekodrop): envía una descarga terminada de tu PC con Windows a tu iPhone. [Más programas](https://getomniget.com/docs/works-with).

This project is tested with BrowserStack

Programas de código abierto que hemos solicitado: [Snyk](https://snyk.io) · [BugSnag](https://www.bugsnag.com).

<p align="center">
  <a href="https://www.bugsnag.com"><img src="assets/readme/bugsnag.svg" alt="BugSnag" height="40" /></a>
</p>

<p align="center">
  <img src="assets/readme/loop-install.webp" alt="Loop, la mascota de OmniGet, entrega un paquete naranja con una marca verde" width="420" />
</p>

Loop es la mascota de OmniGet. El fan art es bienvenido; las ilustraciones originales no pueden usarse con fines comerciales ni redistribuirse modificadas.

<p align="center">
  <a href="https://getomniget.com/download"><b>Descargar OmniGet</b></a> · <a href="https://getomniget.com">getomniget.com</a> · <a href="LICENSE">GPL-3.0</a> · Creado por <a href="https://tonho.wtf/en/projetos/omniget">Antonio Leandro</a> · <a href="https://www.instagram.com/tonhowtf/">@tonhowtf en Instagram</a>
</p>
