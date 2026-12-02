<h1 align="center">OmniGet</h1>

<p align="center">
  <b>English</b>
  · <a href="README.pt-BR.md">Português (Brasil)</a>
  · <a href="README.ru.md">Русский</a>
  · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="https://getomniget.com"><img src="assets/readme/loop-mcp-hero.gif" alt="Loop, the OmniGet mascot, rides an orange plug like a rocket while its cables reach three terminal windows" width="820" /></a>
</p>

<h3 align="center">A local MCP server for your coding agent. A downloader for any link. One free app.</h3>

<p align="center">
  Connect Claude Code, Codex, Cursor, VS Code or Gemini CLI and your agent works on your own computer, with your own logged-in accounts.<br/>
  It is also a downloader on its own: paste a link and keep the video, the music, the torrent or the course you bought.
</p>

<p align="center">
  <a href="https://getomniget.com/download"><img src="https://img.shields.io/badge/Download_for_Windows,_macOS_or_Linux-→-F28500?style=for-the-badge" alt="Download OmniGet for Windows, macOS or Linux" height="40" /></a>
</p>

<p align="center">
  <sub>Free and open source · No account · Runs on your computer · macOS build notarized by Apple · SHA-256 for every file</sub>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/releases/latest"><img src="https://img.shields.io/github/v/release/tonhowtf/omniget?style=flat-square&color=F28500&label=release" alt="Latest release" /></a>
  <a href="https://github.com/tonhowtf/omniget/stargazers"><img src="https://img.shields.io/github/stars/tonhowtf/omniget?style=flat-square&color=F28500" alt="GitHub stars" /></a>
  <a href="https://github.com/tonhowtf/omniget/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/tonhowtf/omniget/ci.yml?branch=main&style=flat-square&label=CI" alt="CI status" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2AA845?style=flat-square" alt="License GPL-3.0" /></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/tonhowtf/omniget"><img src="https://api.scorecard.dev/projects/github.com/tonhowtf/omniget/badge?style=flat-square" alt="OpenSSF Scorecard" /></a>
  <a href="https://hosted.weblate.org/engage/omniget/"><img src="https://hosted.weblate.org/widget/omniget/frontend-json/svg-badge.svg" alt="Translation status" /></a>
  <a href="https://glama.ai/mcp/servers/tonhowtf/omniget"><img src="https://glama.ai/mcp/servers/tonhowtf/omniget/badges/score.svg" alt="OmniGet MCP server on Glama" height="20" /></a>
  <a href="https://discord.gg/jgdxyPy7Vn"><img src="https://img.shields.io/badge/chat-community-5865F2?style=flat-square" alt="Community chat" /></a>
</p>

<p align="center">
  Supported by <a href="https://www.coderabbit.ai">CodeRabbit</a> · <a href="https://www.greptile.com">Greptile</a> · <a href="https://icons8.com">Icons8</a> · <a href="https://www.lowping.com.br">LowPing</a> · <a href="https://signpath.org">SignPath</a> · <a href="https://squarecloud.app">Square Cloud</a>
</p>

<p align="center">
  This is the original OmniGet. Official builds come only from this repository and <a href="https://getomniget.com">getomniget.com</a>. See <a href="#official-channels">official channels</a>.
</p>

<p align="center">
  <a href="#connect-in-one-minute">Connect an agent</a> · <a href="#what-your-agent-can-do">Agent tools</a> · <a href="#you-stay-in-control">Safety</a> · <a href="#the-canvas">Canvas</a> · <a href="#the-downloader">Downloader</a> · <a href="#keep-what-is-yours">Courses</a> · <a href="#tools">Tools</a> · <a href="#install">Install</a> · <a href="#faq">FAQ</a> · <a href="#official-channels">Official channels</a>
</p>

https://github.com/user-attachments/assets/35f10eaa-8035-4844-9a1d-efb097be1f9a

---

- **One local MCP server instead of ten.** Connect Claude Code, Codex, Cursor, VS Code or Gemini CLI with one pasted line and one click.
- **Your own sessions, never the cloud.** Everything runs locally on `127.0.0.1` in a lightweight Rust/Tauri app — your cookies, tokens and files stay on your disk.
- **You stay in control.** Per-tool tokens, scoped permissions and explicit approval in the OmniGet window before destructive actions.
- **A full native downloader built in.** Paste any link or use the browser extension for video, audio, galleries, torrents and the courses you bought — toggle **Downloads only** when you just want the downloader.

---

## Two ways to use it

<table>
  <tr>
    <th width="50%">Connect your agent</th>
    <th width="50%">Just download</th>
  </tr>
  <tr>
    <td><img src="assets/readme/agent-download.gif" alt="An agent asks OmniGet for two films from the Internet Archive; the Downloads screen shows each one go from queued to complete" /></td>
    <td><img src="assets/readme/paste-link.gif" alt="A link is pasted on the Home screen, the video card appears, Download video is clicked and the Downloads page shows it finish" /></td>
  </tr>
  <tr>
    <td valign="top">One pasted line connects Claude Code, Codex, Cursor, VS Code or Gemini CLI. The agent downloads, transcribes, reads logged-in pages and your chats. New connections and cleanups wait for your click in the OmniGet window.<br/><br/><a href="#connect-in-one-minute"><b>Connect in one minute →</b></a></td>
    <td valign="top">Paste a link, pick a quality, press Enter. Video, audio, galleries, torrents and the courses you bought. No terminal, no Python, nothing else to install.<br/><br/><a href="#the-downloader"><b>The downloader →</b></a></td>
  </tr>
</table>

The whole app in 84 seconds:

https://github.com/user-attachments/assets/35f10eaa-8035-4844-9a1d-efb097be1f9a

---

## Connect in one minute

<p align="center">
  <img src="assets/readme/loop-connect.webp" alt="Loop slams a green button with a check mark; a locked cable links it to a terminal" width="820" />
</p>

**1.** Open OmniGet.

**2.** Paste this line into Claude Code, Codex, Gemini CLI, Cursor or any agent that can run a command:

```text
Connect to OmniGet: run curl -s "http://127.0.0.1:47720/connect" and follow the steps.
```

**3.** OmniGet comes to the front with the tool's name and a short code. Check the code and click **Allow**.

OmniGet writes its server and a private token into that tool's own config. Restart the tool and the OmniGet tools are there. Prefer buttons? **Settings → AI & agents → Connect to other apps** does the same: name the AI, pick what it can do and copy the prompt. The same form connects an AI that runs in the cloud, such as ChatGPT, Claude on the web or Grok: pick **In the cloud**.

<p align="center">
  <img src="assets/readme/mcp-connect.webp" alt="The Connect to other apps section in Settings: a name for the AI, On this computer or In the cloud, what it can do, and one button that creates the access and copies the prompt" width="860" />
</p>

Only on Claude Code? The plugin takes three commands and fetches and transcribes links without the desktop app. The last one installs yt-dlp and FFmpeg if they are missing:

```text
/plugin marketplace add tonhowtf/omniget
/plugin install omniget@omniget
/omniget:setup
```

Then just ask:

```text
Download this playlist as audio and tell me when every file is done: <url>
Here are 12 links. Queue them, wait, and tell me which failed and why.
Turn this folder into one file I can paste into a prompt, under 50k tokens.
What is using port 3000? Stop it.
Read today's messages in my study group chat and list what I still have to answer.
Download every lesson of this course in order and tell me which ones were skipped: <url>
```

### Configure it by hand

The server speaks MCP over HTTP at `http://127.0.0.1:47720/mcp`. Create a connection in **Settings → AI & agents → Connect to other apps → More options** to get a token and a ready-made snippet for your tool.

<details>
<summary><b>Claude Code</b></summary>

```bash
read -rs OMNIGET_MCP_TOKEN && export OMNIGET_MCP_TOKEN
claude mcp add --transport http --scope project omniget http://127.0.0.1:47720/mcp \
  --header 'Authorization: Bearer ${OMNIGET_MCP_TOKEN}'
```

</details>

<details>
<summary><b>Cursor</b> (<code>.cursor/mcp.json</code>)</summary>

```json
{
  "mcpServers": {
    "omniget": {
      "url": "http://127.0.0.1:47720/mcp",
      "headers": { "Authorization": "Bearer YOUR_TOKEN" }
    }
  }
}
```

</details>

<details>
<summary><b>VS Code</b> (<code>.vscode/mcp.json</code>)</summary>

```json
{
  "servers": {
    "omniget": {
      "type": "http",
      "url": "http://127.0.0.1:47720/mcp",
      "headers": { "Authorization": "Bearer YOUR_TOKEN" }
    }
  }
}
```

</details>

<details>
<summary><b>Codex</b> (<code>~/.codex/config.toml</code>)</summary>

```toml
[mcp_servers.omniget]
url = "http://127.0.0.1:47720/mcp"
http_headers = { Authorization = "Bearer YOUR_TOKEN" }
```

</details>

<details>
<summary><b>Claude Desktop and other stdio-only clients</b></summary>

`omniget-mcp` ships with every release and bridges stdio to the running app.

```json
{
  "mcpServers": {
    "omniget": {
      "command": "omniget-mcp",
      "env": {
        "OMNIGET_MCP_URL": "http://127.0.0.1:47720/mcp",
        "OMNIGET_MCP_TOKEN": "YOUR_TOKEN"
      }
    }
  }
}
```

</details>

<details>
<summary><b>It does not connect</b></summary>

- **`APP_NOT_RUNNING`**: open OmniGet and keep the server on in **Settings → AI & agents**.
- **`UNAUTHORIZED` or 401**: the token is missing or was revoked. Create a connection again and paste the new snippet.
- **A tool is missing**: the connection does not have that permission. Tick it under **More options**.
- **Port in use**: OmniGet tries 47720 to 47729; the settings page shows the one in use.

</details>

---

## What your agent can do

<p align="center">
  <img src="assets/readme/loop-tools.webp" alt="Loop opens a red toolbox and a wrench, film, music note, magnifier, broom, camera and microphone fly out toward a terminal" width="820" />
</p>

| | |
|---|---|
| **Downloads** | Queue one link or twenty, list formats, wait, pause, retry, read the diagnosis when one fails |
| **Whole sites and courses** | Drive the built-in browser, read a page within a token budget, download a course in order, write a connector for a new site |
| **Files and media** | Convert, read finished files, search your book library |
| **Developer tools** | Folder to one prompt-ready file, page to clean Markdown, a site crawled into files, a pool of rotating proxies, HTTP requests, ports, JSON, JWT, hashes, regex, FTP and SFTP |
| **Chats and feeds** | Read and reply in your linked chats and social feeds, with your own session |
| **Agents** | List workspaces, start and follow jobs, read diffs, see pending approvals, drive the Canvas |
| **Memory** | Recall and teach what the app remembers between sessions |
| **Your computer** | Scan for junk and plan a cleanup; running it waits for your click |

Results come back as structured data, long ones are cut to a limit and saved to a file, and every error says what to do next.

---

## You stay in control

<p align="center">
  <img src="assets/readme/loop-privacy.webp" alt="Loop sits on a closed laptop holding a key, in front of a shield with a padlock" width="820" />
</p>

- **Local only.** The server listens on `127.0.0.1` and refuses requests from web pages.
- **A token per tool.** Each connection has its own token and only the permissions you tick. Revoke one without touching the others.
- **Your click, not the agent's.** New connections, cleanups and anything written to your Telegram account wait for you in the OmniGet window. Other messages and posts on your accounts wait too when **Ask me first** is on; it is off by default. An agent can never approve its own request.
- **Secrets stay put.** Cookies, tokens and keys are never returned to an agent.
- **No account, no telemetry** about what you download. OmniGet goes online for the sites you ask for, for updates, and for the model provider you configured.

---

## The Canvas

<p align="center">
  <img src="assets/readme/loop-canvas.webp" alt="Loop holds four colored cords that reach four terminal windows around it" width="820" />
</p>

A board where Claude Code, Codex, Gemini CLI, OpenCode or a local model run side by side in terminals. Draw a cord and two agents can talk. Turn on **Lead Mode** and one agent recruits and coordinates the others. Usage limits for each account sit on the edge of the screen.

<p align="center">
  <img src="assets/readme/canvas.webp" alt="The Canvas with an agent terminal that fixed a failing test, a second terminal showing the test passing and a note with the plan, joined by cords" width="860" />
</p>

---

## The downloader

<p align="center">
  <img src="assets/readme/loop-downloader.webp" alt="A chain link breaks and a clapperboard, a music note, a photo and books fly toward Loop, who catches them" width="820" />
</p>

Paste a link, pick a quality, press Enter. No link yet? Type a few words in the same bar to search videos.

<p align="center">
  <img src="assets/readme/link-card.webp" alt="The Home screen after a link is pasted: the video title and length, a Download video button and the choice between Auto, Audio only and Video without sound" width="860" />
</p>

**Quality and more** opens the rest: audio only or video without sound, the audio language when the video has more than one, the folder, only a section of the video, or a time to start later.

<p align="center">
  <img src="assets/readme/downloads.webp" alt="The Downloads page with three finished downloads, each with Open and Show in folder" width="860" />
</p>

| | |
|---|---|
| **Video and audio** | Own extractors for YouTube, Instagram, TikTok, X, Reddit, Bilibili, Twitch, Vimeo and more, plus every site [yt-dlp](https://github.com/yt-dlp/yt-dlp) supports. Up to 4K, with a **Most compatible** video format in Settings for players that cannot open newer codecs, or audio as M4A, MP3, Opus, FLAC, WAV |
| **Galleries** | Whole galleries and profiles through [gallery-dl](https://github.com/mikf/gallery-dl) |
| **Files** | Magnet links and `.torrent`, direct links in parallel chunks, HLS streams, live recordings |
| **Papers and models** | arXiv links save the PDF plus a Markdown copy with the formulas as LaTeX, ready for your agent. Hugging Face model and dataset files and GitHub release assets, with resume |
| **Telegram** | Messages, albums, ranges and whole chats with your own account |
| **The queue** | Resume, retry with backoff, rules per site, followed channels, a speed limit, a pool of proxies, survives a restart |
| **Browser extension** | Chrome, Edge, Brave and Firefox: send a page or its media to OmniGet with your login |

yt-dlp, FFmpeg, aria2 and gallery-dl install and update themselves. No Python, no PATH, no terminal.

Only want this part? **Settings → Appearance → Downloads only** hides Tools and the Canvas.

---

## Keep what is yours

<p align="center">
  <img src="assets/readme/loop-courses.webp" alt="Loop carries a stack of numbered lessons, books and a PDF toward a laptop with a folder on its screen" width="820" />
</p>

OmniGet started as a way to keep the courses people had paid for, and it still does that.

- **Courses you bought.** Open the course in the built-in browser, sign in with your own account and tick the lessons. They come down in order, with their subtitles and documents. Run it again later and only what is missing is downloaded.
- **Watch them offline.** Video Player turns the folder into a course: subfolders become modules, PDFs and code stay attached to their lesson, and it remembers the lesson you stopped on.
- **Or ask your agent.** The same downloader is a set of MCP tools, so `download this course in order` is one sentence.
- **Your files, your disk.** Everything lands in a folder you choose, in formats any player opens. No account, no cloud copy, nothing to renew.
- **Your own session.** OmniGet opens only what your login already opens. Lessons with copy protection stay in the list, marked **Protected**, and are skipped.

Step by step in the [Global Downloader guide](https://getomniget.com/docs/global-downloader).

---

## Tools

<p align="center">
  <img src="assets/readme/tools-hub.webp" alt="The Tools page with cards grouped by Media and Download" width="860" />
</p>

| | |
|---|---|
| **Media** | Music · Video Player · Tube Player · Read · Photos |
| **Download** | Built-in Browser · Telegram |
| **Create** | Converter · PDF · Remove Background · Capture · Studio · Dictation |
| **Design** | Palette · Fonts · Icons · Motion · Board · Components |
| **Social** | Phone Chats · Server Chats · Short Posts · Photo Feed · Clip Feed · Forums · Pin Boards · Code Hub · Research |
| **Developer** | DevTools · Repo to Prompt · Scrape · API |
| **System** | Transfer · System Cleaner |

<p align="center">
  <img src="assets/readme/cleaner.webp" alt="The System Cleaner showing the junk found, by category" width="860" />
</p>

System Cleaner scans, shows a plan, and runs only after you approve. Files go to a quarantine or the Trash, and **History** undoes it.

### Quick tools

<p align="center">
  <img src="assets/readme/loop-quick-tools.webp" alt="Loop hangs upside down from a menu bar and holds open a small panel with six round buttons" width="820" />
</p>

<p align="center">
  <img src="assets/readme/quick-tools.webp" alt="The Quick tools panel: Paste link, Capture, Dictation, Palette, Ports and Cleaner, keep awake, CPU, memory, disk and network, the busiest processes and the output volume" width="380" />
</p>

Loop sits in your menu bar or tray. One click on the icon opens a small panel: paste a link to download, keep the computer awake, clipboard history, saved snippets, a live system monitor, the volume, and shortcuts to capture, dictation, the color picker, ports and the cleaner. On Windows, macOS and Linux; each system shows only what works there. With the panel closed, only what you turned on keeps running.

---

## Install

<p align="center">
  <img src="assets/readme/loop-install.webp" alt="Loop hands over an orange parcel with a green check mark, in front of a desktop, a laptop and an old terminal" width="820" />
</p>

**[Download from getomniget.com](https://getomniget.com/download)**. The page lists the SHA-256 of every file. Updates arrive inside the app.

| | |
|---|---|
| **Windows 10 and 11** | Installer `.exe`, portable `.exe`, `.msi` |
| **macOS 10.15+** | `.dmg` for Apple Silicon and Intel |
| **Linux** | `.deb`, `.rpm`, `.AppImage` for x86_64 |

On macOS you can also install with Homebrew:

```bash
brew tap tonhowtf/tap
brew install --cask omniget
```

On Linux, one line picks the `.deb`, `.rpm` or AppImage for your system and checks its SHA-256 before installing:

```bash
curl -fsSL https://getomniget.com/install.sh | sh
```

On Linux, one line picks the `.deb`, `.rpm` or AppImage for your system and checks its SHA-256 before installing:

```bash
curl -fsSL https://getomniget.com/install.sh | sh
```

<details>
<summary>First launch warnings and antivirus</summary>

- **macOS:** the app is signed with a Developer ID and notarized by Apple, so it opens like any other app. A copy older than 1.0.2 was not: if Gatekeeper calls that one "damaged", install the current version.
- **Windows:** the installer is not signed yet, so SmartScreen shows a blue box once. Click **More info**, then **Run anyway**.
- **Linux AppImage:** on a libfuse error, run `sudo apt install libfuse2` or use the `.deb`.
- **Antivirus:** a few engines flag new unsigned Windows builds by mistake. Compare the file's SHA-256 with `SHA256SUMS`, then report the false positive to the vendor. Do not turn your antivirus off.

</details>

<details>
<summary>Command line</summary>

`omniget-cli` and `omniget-mcp` come with every release. Add `--json` for machine-readable output.

```bash
omniget-cli info <url>                        # title, formats and size
omniget-cli download <url> -q 1080 -o ~/Videos
omniget-cli batch links.txt -m 3              # one URL per line, 3 at a time
omniget-cli convert notes.md --to html
omniget-cli usage --watch 60                  # usage limits per account
```

The [`claude-plugin/`](claude-plugin/omniget) folder is a Claude Code plugin that fetches and transcribes media from a link, with or without the desktop app.

</details>

<details>
<summary>Build from source</summary>

You need [Rust](https://rustup.rs/) (pinned in `rust-toolchain.toml`), [Node.js](https://nodejs.org/) (see `.nvmrc`) and [pnpm](https://pnpm.io/).

```bash
pnpm install
pnpm tauri dev
```

`pnpm tauri dev` uses its own profile, so it never touches an installed OmniGet. `pnpm dev:web` opens the interface in a browser with no Rust build. Read [CONTRIBUTING.md](CONTRIBUTING.md) before sending code.

</details>

---

## FAQ

<p align="center">
  <img src="assets/readme/loop-faq.webp" alt="Loop reads a blue book under a light bulb while question marks around it turn into check marks" width="820" />
</p>

### What is OmniGet?

A free, open source desktop app for Windows, macOS and Linux. Its main part is a local MCP server that gives your coding agent a toolbox for downloads, media, files, your chats and your computer. It is also a downloader on its own: paste a link, get the file, or keep an offline copy of a course you bought.

### Is OmniGet free?

Yes. It is licensed under GPL-3.0, needs no account and has no telemetry about what you download.

### Do I need an AI agent to use OmniGet?

No. Paste a link on the Home screen and the file comes down; nothing else has to be set up. If you only want the downloader, **Settings → Appearance → Downloads only** hides Tools and the Canvas.

### Do I need an API key or a paid plan?

No. Downloads, the tools and the MCP server work with no key and no subscription. An agent you connect runs on its own account, the one you already use in Claude Code, Codex or Cursor. A key is only asked for the optional parts that call a model or a paid service themselves, such as summaries, and you choose the provider.

### Which AI agents work with OmniGet?

Claude Code, Codex, Gemini CLI, Cursor and VS Code connect to the MCP server over HTTP. Claude Desktop and other stdio-only clients use the `omniget-mcp` adapter that ships with every release. See [Connect in one minute](#connect-in-one-minute).

### Can ChatGPT, Claude on the web or Grok use it?

Yes. In **Settings → AI & agents → Connect to other apps**, pick **In the cloud** when you create the access, then paste the prompt into that AI.

### Can an agent act on my computer without asking me?

Only inside the permissions you ticked for that connection. The server listens on `127.0.0.1` only and each connection has its own token. A new connection, a cleanup and anything written to your Telegram account always wait for your click in the OmniGet window. Other messages and posts on your accounts wait too when **Ask me first** is on in the connection settings; it is off by default, so turn it on if you grant those permissions. An agent can never approve its own request. See [You stay in control](#you-stay-in-control).

### Do I need to install yt-dlp, FFmpeg or Python?

No. OmniGet installs and updates yt-dlp, FFmpeg and gallery-dl by itself, and checks the hash of each tool before using it.

### Which sites can OmniGet download from?

YouTube, Instagram, TikTok, X, Reddit, Bilibili, Twitch and Vimeo have their own extractors, and every site yt-dlp supports works too. It also takes galleries through gallery-dl, magnet links and `.torrent` files, and direct links.

### Where do my files go?

To the folder set in **Settings → Downloads → Where files go**. You can also be asked for a folder on every download, and have files sorted into one folder per site.

### Can I get only the audio, or only a part of a video?

Yes. After you paste a link, **Quality and more** has audio only, video without sound, the audio language when the video has more than one, and a start and end time to keep only a section.

### Does OmniGet download online courses?

Yes, the ones your own account can open. Open the course in the built-in browser, sign in and pick the lessons; lessons with copy protection are marked **Protected** and skipped. See [Keep what is yours](#keep-what-is-yours).

### Does OmniGet bypass DRM or paywalls?

No. It downloads what your own session can already open. See [Fair use](#fair-use).

### Why does Windows show a warning on first launch?

The Windows installer is not signed yet, so SmartScreen asks once. [Install](#install) says what to click, and the [download page](https://getomniget.com/download) lists the SHA-256 of every file so you can check yours. The macOS build is signed and notarized by Apple and opens without a warning.

### How do I update?

Updates arrive inside the app. The `.deb`, `.rpm`, Flatpak and portable copies do not update themselves: they send you to the download page.

### Which OmniGet is the original?

This one. See [Official channels](#official-channels).

### How can I help?

Read [CONTRIBUTING.md](CONTRIBUTING.md) and [ARCHITECTURE.md](ARCHITECTURE.md), pick a [good first issue](https://github.com/tonhowtf/omniget/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22), or [translate the interface](https://hosted.weblate.org/engage/omniget/) in your browser.

More answers in the [docs FAQ](https://getomniget.com/docs/faq).

---

## Official channels

OmniGet is published in these places and nowhere else:

| | |
|---|---|
| **Source code and releases** | [github.com/tonhowtf/omniget](https://github.com/tonhowtf/omniget) |
| **Website and downloads** | [getomniget.com](https://getomniget.com) |
| **Homebrew** | `tonhowtf/tap` |
| **Community** | [getomniget.com/community](https://getomniget.com/community) |
| **Author** | [@tonhowtf](https://github.com/tonhowtf) |

The application identifier of the original is `wtf.tonho.omniget`, and every official file matches the SHA-256 list on the [download page](https://getomniget.com/download).

Forks are legal under GPL-3.0 and welcome. They are separate projects, with their own builds and their own updates, and the author of OmniGet cannot fix or answer for them. A website, store page or package that uses the OmniGet name and sends you to another repository is not ours. That includes the domain `omniget.cn` and the address `OpenSelena/omniget`, which now opens a fork called LibreGet. [getomniget.com/forks](https://getomniget.com/forks) tells them apart.

## Fair use

OmniGet downloads what your own session can already open. It does not bypass DRM, break paywalls or share credentials. It is meant for personal copies and content you have the right to keep; you are responsible for copyright and each platform's terms. Platform owners: see [PLATFORM-OWNERS.md](PLATFORM-OWNERS.md).

## Contributing

[Contributing guide](CONTRIBUTING.md) · [Architecture](ARCHITECTURE.md) · [Governance](GOVERNANCE.md) · [Get help](SUPPORT.md) · [Security policy](SECURITY.md) · [Code of conduct](CODE_OF_CONDUCT.md)

[Report a problem](https://getomniget.com/contact) · [Translate](https://hosted.weblate.org/engage/omniget/) · [Community](https://getomniget.com/community) · [Changelog](CHANGELOG.md) · [Media kit](MEDIA-KIT.md)

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/graphs/contributors"><img src="https://contrib.rocks/image?repo=tonhowtf/omniget&max=48" alt="People who contributed to OmniGet" /></a>
</p>

<p align="center">
  <a href="https://star-history.com/#tonhowtf/omniget&Date">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=tonhowtf/omniget&type=Date&theme=dark" />
      <img src="https://api.star-history.com/svg?repos=tonhowtf/omniget&type=Date" alt="OmniGet GitHub stars over time" width="640" />
    </picture>
  </a>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/graphs/contributors"><img src="https://contrib.rocks/image?repo=tonhowtf/omniget&max=48" alt="People who contributed to OmniGet" /></a>
</p>

<p align="center">
  <a href="https://star-history.com/#tonhowtf/omniget&Date">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=tonhowtf/omniget&type=Date&theme=dark" />
      <img src="https://api.star-history.com/svg?repos=tonhowtf/omniget&type=Date" alt="OmniGet GitHub stars over time" width="640" />
    </picture>
  </a>
</p>

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

- Authors and approvers: [Antonio Leandro](https://github.com/tonhowtf). Every release is approved by hand before it is signed.
- Reviewers: pull requests from contributors are reviewed by the author before they are merged.
- Signed binaries are built by GitHub Actions from this repository only.
- Privacy: see the [privacy policy](https://getomniget.com/privacy). OmniGet sends nothing to other systems unless you ask it to.

## Credits

Built on [yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org/), [gallery-dl](https://github.com/mikf/gallery-dl), [aria2](https://aria2.github.io/), [librqbit](https://github.com/ikatson/rqbit), [grammers](https://github.com/Lonami/grammers), [whisper.cpp](https://github.com/ggml-org/whisper.cpp), [Tauri](https://tauri.app) and [Svelte](https://svelte.dev). Full list with licenses in [THIRD_PARTY.md](THIRD_PARTY.md).

Loop is OmniGet's mascot. Fan art is welcome; the original artwork may not be used commercially or redistributed modified.

<p align="center">
  <a href="https://getomniget.com/download"><b>Download OmniGet</b></a> · <a href="https://getomniget.com">getomniget.com</a> · <a href="LICENSE">GPL-3.0</a> · Made by <a href="https://tonho.wtf/en/projetos/omniget">Antonio Leandro</a>
</p>
