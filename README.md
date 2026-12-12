<h1 align="center">OmniGet</h1>

<h3 align="center">A local MCP server for your coding agent. A downloader for any link. One free app.</h3>

<p align="center">
  Connect Claude Code, Codex, Cursor, VS Code or Gemini CLI and your agent works on your own computer, with your own logged-in accounts: X, Instagram, TikTok, Reddit, WhatsApp, Telegram.<br/>
  Or just paste a link and keep the video, the music, the torrent or the course you bought. yt-dlp and FFmpeg install themselves.
</p>

<p align="center">
  <a href="https://getomniget.com/download"><img src="https://img.shields.io/badge/Download_for_Windows,_macOS_or_Linux-→-F28500?style=for-the-badge" alt="Download OmniGet for Windows, macOS or Linux" height="40" /></a>
</p>

<p align="center">
  <sub>Free and open source · No account · Runs on your computer · macOS build notarized by Apple · SHA-256 for every file</sub>
</p>

<p align="center">
  <b>English</b>
  · <a href="README.pt-BR.md">Português (Brasil)</a>
  · <a href="README.ru.md">Русский</a>
  · <a href="README.zh-CN.md">简体中文</a>
</p>

<table>
  <tr>
    <th width="50%">Connect your agent</th>
    <th width="50%">Just download</th>
  </tr>
  <tr>
    <td><img src="assets/readme/agent-connect.gif" alt="OmniGet asks whether Claude Code may connect and Allow is clicked; then Claude Code is asked for three notes and they appear on the OmniGet canvas" /></td>
    <td><img src="assets/readme/paste-link.gif" alt="A link is pasted on the Home screen, under Loop the mascot; the video card appears, Download is clicked and the Downloads page shows it finish" /></td>
  </tr>
  <tr>
    <td valign="top">Paste one line, click <b>Allow</b>, then ask. The agent reads logged-in pages and your chats, packs a folder into one prompt and queues downloads (on macOS for now).<br/><br/><a href="#connect-in-one-minute"><b>Connect in one minute →</b></a></td>
    <td valign="top">Paste a link, pick a quality, press Enter. No terminal, no Python, nothing else to install. Courses from Hotmart, Udemy or Kiwify come down in order, with your own login.<br/><br/><a href="#the-downloader"><b>The downloader →</b></a></td>
  </tr>
</table>

<p align="center">
  This is the original OmniGet. Official builds come only from this repository and <a href="https://getomniget.com">getomniget.com</a>. See <a href="#official-channels">official channels</a>.
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/releases/latest"><img src="https://img.shields.io/github/v/release/tonhowtf/omniget?style=flat-square&color=F28500&label=release" alt="Latest release" /></a>
  <a href="https://github.com/tonhowtf/omniget/releases"><img src="https://img.shields.io/github/downloads/tonhowtf/omniget/total?style=flat-square&color=2AA845" alt="GitHub Downloads" /></a>
  <a href="https://github.com/tonhowtf/omniget/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/tonhowtf/omniget/ci.yml?branch=main&style=flat-square&label=CI" alt="CI status" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2AA845?style=flat-square" alt="License GPL-3.0" /></a>
  <a href="https://discord.gg/jgdxyPy7Vn"><img src="https://img.shields.io/badge/chat-community-5865F2?style=flat-square" alt="Community chat" /></a>
</p>

---

## Connect in one minute

**1.** [Download](https://getomniget.com/download) and open OmniGet.

**2.** Paste this line into Claude Code, Codex, Gemini CLI, Cursor or any agent that can run a command:

```text
Connect to OmniGet: run curl -s "http://127.0.0.1:47720/connect" and follow the steps.
```

**3.** OmniGet comes to the front with the tool's name and a short code. Check the code and click **Allow**.

<p align="center">
  <img src="assets/readme/loop-connect.webp" alt="Loop, the OmniGet mascot, slams a green button with a check mark; a locked cable links it to a terminal" width="720" />
</p>

Restart the tool and the OmniGet tools are there. Then just ask:

```text
Turn this folder into one file I can paste into a prompt, under 50k tokens.
What is using port 3000? Stop it.
Download this playlist as audio and tell me when every file is done: <url> (macOS for now)
Here are 12 links. Queue them, wait, and tell me which failed and why. (macOS for now)
```

Only on Claude Code? The plugin fetches and transcribes links without the desktop app:

```text
/plugin marketplace add tonhowtf/omniget
/plugin install omniget@omniget
/omniget:setup
```

ChatGPT, Claude on the web and Grok connect too: **Settings → AI & agents → Connect to other apps → In the cloud**. Setup by hand for Cursor, VS Code, Codex and Claude Desktop, and what to do when it does not connect, are in the [MCP server guide](https://getomniget.com/docs/mcp-server).

## What your agent can do

| | |
|---|---|
| **Downloads** | Queue one link or twenty, list formats, wait, pause, retry, read the diagnosis when one fails. Downloads started by an agent run on macOS for now |
| **Whole sites and courses** | Drive the built-in browser, read a page within a token budget, download a course in order, write a connector for a new site |
| **Files and media** | Convert, read finished files, search your book library |
| **Developer tools** | Folder to one prompt-ready file, page to clean Markdown, a site crawled into files, HTTP requests, ports, JSON, JWT, hashes, regex, FTP and SFTP |
| **Social accounts** | X, Instagram, TikTok, Reddit, Pinterest and GitHub with your own login: read, search, post, reply, export. [More below](#your-social-accounts-as-tools) |
| **Chats** | WhatsApp, Telegram and Discord: read, send, schedule a message, download media, export a conversation |
| **Scraping** | A page as Markdown, a whole site crawled, a real browser with your session, the API behind a page, proxies. [More below](#scraping-and-research) |
| **Your computer** | Scan for junk and plan a cleanup; running it waits for your click |

Results come back as structured data, and every error says what to do next.

## Your social accounts, as tools

Sign in once inside OmniGet and your agent uses the session you already have. There is no API key to buy and no developer account to request.

| | Read | Act |
|---|---|---|
| **X (Twitter)** | Timeline, search with operators, profiles, replies, mentions, bookmarks | Post, reply, like, repost, follow |
| **Instagram** | Feed, profiles, posts, comments, saved | Like, comment, follow |
| **TikTok** | For You, search, profiles, videos, comments | Like, comment, follow |
| **Reddit** | Front page, subreddits, posts, comment trees, search | Vote, comment, post, save |
| **Pinterest** | Home feed, boards, pins, search | Save a pin, follow |
| **GitHub** | Repositories, releases, issues, stargazers, trending | Star, follow, comment, open an issue |

On top of each network: post analytics, follower and following lists you can sync and export to a file, monitors that watch a keyword or an account, a digest of what happened, and scheduled posts. In the app these screens are called Short Posts, Photo Feed, Clip Feed, Forums, Pin Boards and Code Hub.

Posts and comments reach the agent marked as outside content, not as instructions. Turn on **Ask me first** and every post, like or follow waits for your click.

## Scraping and research

- **A page as clean Markdown.** Or pick elements by selector or by text. Point at one element and get every element shaped like it.
- **A whole site into a folder.** The crawler obeys `robots.txt` and continues where it stopped.
- **A real browser with your login.** When a plain request is blocked, the built-in browser opens the page with your session. The agent reads it within a token budget, clicks, types and scrolls.
- **The API behind a page.** Read the network log and the response bodies, write a connector once and reuse it.
- **Proxies.** Keep a pool, check it, rotate it. OmniGet finds a proxy app already running on your computer.
- **HTTP requests** with status, timing and redirects.
- **Public data in bulk.** With your own ScrapeCreators key: TikTok, Instagram, YouTube, Reddit and ad libraries.
- **Exports.** Follower lists and post analytics to a file; chat history to HTML, JSON or text.

OmniGet does not solve captchas or get around a login. When a page needs you, the agent stops and asks.

## You stay in control

- **Local only.** The server listens on `127.0.0.1` and refuses requests from web pages.
- **A token per tool.** Each connection has its own token. Revoke one without touching the others.
- **Your click, not the agent's.** New connections, cleanups and anything written to your Telegram account wait for you in the OmniGet window. Turn on **Ask me first** and other messages and posts on your accounts wait too; it is off by default. An agent can never approve its own request.
- **Secrets stay put.** Cookies, tokens and keys are never returned to an agent.
- **No account, no telemetry** about what you download. OmniGet goes online for the sites you ask for, for updates, and for the model provider you configured.

Found a security problem? Report it in private: [SECURITY.md](SECURITY.md).

## The downloader

Paste a link, pick a quality, press Enter. No link yet? Type a few words in the same bar to search videos.

| | |
|---|---|
| **Video and audio** | Own extractors for YouTube, Instagram, TikTok, X, Reddit, Bilibili, Twitch, Vimeo and more, plus every site [yt-dlp](https://github.com/yt-dlp/yt-dlp) supports. Up to 4K, or audio as M4A, MP3, Opus, FLAC, WAV |
| **Galleries** | Whole galleries and profiles through [gallery-dl](https://github.com/mikf/gallery-dl) |
| **Files** | Magnet links and `.torrent`, direct links in parallel chunks, HLS streams, live recordings |
| **Papers and models** | arXiv PDFs with a Markdown copy, Hugging Face files and GitHub release assets, with resume |
| **The queue** | Resume, retry with backoff, rules per site, followed channels, a speed limit, survives a restart |
| **Browser extension** | Chrome, Edge, Brave and Firefox: send a page or its media to OmniGet with your login |

yt-dlp, FFmpeg, aria2 and gallery-dl install and update themselves. Only want this part? **Settings → Appearance → Downloads only** hides Tools and the Canvas.

<a id="keep-what-is-yours"></a>

### Courses you bought: Hotmart, Udemy, Kiwify

OmniGet started as a way to keep the courses people had paid for. Open the course in the built-in browser, sign in with your own account and tick the lessons. They come down in order, with subtitles and documents, into a folder you choose. Lessons with copy protection are marked **Protected** and skipped. Step by step in the [Global Downloader guide](https://getomniget.com/docs/global-downloader).

<a id="the-canvas"></a>

## Canvas and tools

<p align="center">
  <img src="assets/readme/canvas.webp" alt="The Canvas with an agent terminal that fixed a failing test, a second terminal showing the test passing and a note with the plan, joined by cords" width="860" />
</p>

**The Canvas** is a board where Claude Code, Codex, Gemini CLI, OpenCode or a local model run side by side in terminals. Draw a cord and two agents can talk. Turn on **Lead Mode** and one agent recruits and coordinates the others.

<a id="tools"></a>

**Tools** are small apps in the same window, and most of them are MCP tools too.

| | |
|---|---|
| **Media** | Music player with synced lyrics, video player for movies, shows, courses and live TV, YouTube with your account and no ads, a reader for books, comics and manga, a photo gallery |
| **Create** | Screen capture and cutting, captions and reframing for video, background removal, dictation in any app, a whiteboard |
| **Convert** | Documents, images, audio and video between formats; merge, split and shrink PDFs |
| **Design** | Colors, fonts, icons, motion curves, UI components, brand kits |
| **Social and chats** | X, Instagram, TikTok, Reddit, Pinterest, GitHub, WhatsApp, Telegram, Discord, public-data research |
| **Developer** | Folder to prompt, scrape, crawl, HTTP, ports, JSON, JWT, hashes, regex, FTP and SFTP |
| **System** | A cleaner that shows a plan before it runs, a real uninstaller, startup items, battery, quick tools in the menu bar or tray |

Each one has a page in the [docs](https://getomniget.com/docs/superpowers).

## Install

**[Download from getomniget.com](https://getomniget.com/download)**. If an update fails signature verification, stop the update. Download the installer from this page and check its hash before opening it.

| | |
|---|---|
| **Windows 10 and 11** | Installer `.exe`, portable `.zip`, `.msi` |
| **macOS 10.15+** | `.dmg` for Apple Silicon and Intel, or `brew install --cask tonhowtf/tap/omniget` |
| **Linux x86_64** | `.deb`, `.rpm`, `.AppImage`, or `curl -fsSL https://getomniget.com/install.sh \| sh` |

The Homebrew cask may trail the current release. Check its version with `brew info --cask tonhowtf/tap/omniget` before installing.

<details>
<summary>First launch warnings and antivirus</summary>

- **Windows:** the installer is unsigned and SmartScreen may warn about it. Keep protection enabled. Stop if you cannot verify the source or if the file hash differs.
- **macOS:** the app is signed with a Developer ID and notarized by Apple. A copy older than 1.0.2 was not: if Gatekeeper calls that one "damaged", install the current version.
- **Linux AppImage:** on a libfuse error, run `sudo apt install libfuse2` or use the `.deb`.
- **Antivirus:** keep protection enabled. If a scan flags a file, verify its source and hash and share the detection name and file version with the project.

</details>

<details>
<summary>Command line and building from source</summary>

`omniget-cli` and `omniget-mcp` come with every release; see the [command line guide](https://getomniget.com/docs/cli).

```bash
omniget-cli download <url> -q 1080 -o ~/Videos
```

To build, you need [Rust](https://rustup.rs/), [Node.js](https://nodejs.org/) and [pnpm](https://pnpm.io/). `pnpm tauri dev` uses its own profile, so it never touches an installed OmniGet. Read [CONTRIBUTING.md](CONTRIBUTING.md) before sending code.

```bash
pnpm install
pnpm tauri dev
```

</details>

## FAQ

### Can OmniGet download my Hotmart, Udemy or Kiwify course?

Yes, the lessons your own account can open. Open the course under **Courses & Sites**, sign in and tick the lessons. Lessons with copy protection (DRM) are marked **Protected** and skipped, and no setting changes that. See the [Global Downloader guide](https://getomniget.com/docs/global-downloader).

### Where do I download it, and which OmniGet is the original?

[getomniget.com/download](https://getomniget.com/download) and the releases of this repository. Anything else that uses the name is a separate project. See [Official channels](#official-channels).

### Windows or my antivirus shows a warning. Is it safe?

Windows may warn about the unsigned installer. See [Install](#install) and compare your file with the SHA-256 on the [download page](https://getomniget.com/download). The macOS build is signed and notarized.

### A download that used to work now fails. What do I do?

Sites change. Open **Settings → Advanced**, update yt-dlp under **Download engine (yt-dlp, FFmpeg)** and try again. If the site asks for a login or your age, use your browser login. If yt-dlp or FFmpeg will not install or update, **More options** on the same page lets you pick your own copy. More in [troubleshooting](https://getomniget.com/docs/troubleshooting).

### Where did the plugins go?

They are part of the app now. Courses are under **Courses & Sites**, and Telegram and the others are cards on the **Tools** page.

### Do I need an AI agent, an API key or a paid plan?

No. Paste a link on the Home screen and the file comes down. An agent you connect runs on the account you already use in Claude Code, Codex or Cursor.

### Is there an Android or iOS version?

No. OmniGet is a desktop app for Windows, macOS and Linux.

More answers in the [docs FAQ](https://getomniget.com/docs/faq) and in [troubleshooting](https://getomniget.com/docs/troubleshooting).

## Official channels

OmniGet is published in these places and nowhere else:

| | |
|---|---|
| **Source code and releases** | [github.com/tonhowtf/omniget](https://github.com/tonhowtf/omniget) |
| **Website and downloads** | [getomniget.com](https://getomniget.com) |
| **Homebrew** | `tonhowtf/tap` |
| **Community** | [getomniget.com/community](https://getomniget.com/community) |
| **Author** | Antonio Leandro: [GitHub](https://github.com/tonhowtf) · [Instagram](https://www.instagram.com/tonhowtf/) · [X](https://x.com/tonhowtf) |

The application identifier of the original is `wtf.tonho.omniget`, and every official file matches the SHA-256 list on the [download page](https://getomniget.com/download).

Forks are legal under GPL-3.0 and welcome, but they are separate projects. A website, store page or package that uses the OmniGet name and sends you to another repository is not ours. That includes the domain `omniget.cn` and the address `OpenSelena/omniget`, which now opens a different project. [getomniget.com/forks](https://getomniget.com/forks) tells them apart.

## Fair use

OmniGet downloads what your own session can already open. It does not bypass DRM, break paywalls or share credentials. It is meant for personal copies and content you have the right to keep; you are responsible for copyright and each platform's terms. Platform owners: see [PLATFORM-OWNERS.md](PLATFORM-OWNERS.md).

## Contributing

[Contributing guide](CONTRIBUTING.md) · [Architecture](ARCHITECTURE.md) · [Governance](GOVERNANCE.md) · [Get help](SUPPORT.md) · [Security policy](SECURITY.md) · [Code of conduct](CODE_OF_CONDUCT.md) · [Changelog](CHANGELOG.md) · [Media kit](MEDIA-KIT.md)

The interface is translated by volunteers on [Hosted Weblate](https://hosted.weblate.org/engage/omniget/), which hosts OmniGet for free as a libre project. Pick your language there and translate in the browser.

<p align="center">
  <a href="https://hosted.weblate.org/engage/omniget/"><img src="https://hosted.weblate.org/widget/omniget/frontend-json/svg-badge.svg" alt="Translation status on Hosted Weblate" /></a>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/graphs/contributors"><img src="https://contrib.rocks/image?repo=tonhowtf/omniget&max=48" alt="People who contributed to OmniGet" /></a>
</p>

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

- Authors and approvers: [Antonio Leandro](https://github.com/tonhowtf). Every release is approved by hand before it is signed.
- Reviewers: pull requests from contributors are reviewed by the author before they are merged.
- Signed binaries are built by GitHub Actions from this repository only.
- Privacy: see the [privacy policy](https://getomniget.com/privacy). OmniGet sends nothing to other systems unless you ask it to.

## Credits

Built on [yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org/), [gallery-dl](https://github.com/mikf/gallery-dl), [aria2](https://aria2.github.io/), [librqbit](https://github.com/ikatson/rqbit), [grammers](https://github.com/Lonami/grammers), [whisper.cpp](https://github.com/ggml-org/whisper.cpp), [Tauri](https://tauri.app) and [Svelte](https://svelte.dev). Full list with licenses in [THIRD_PARTY.md](THIRD_PARTY.md).

Supported by [Greptile](https://www.greptile.com) · [Icons8](https://icons8.com) · [LowPing](https://www.lowping.com.br) · [SignPath Foundation](https://signpath.org) · [Weblate](https://weblate.org).

<p align="center">
  <img src="assets/readme/loop-install.webp" alt="Loop, the OmniGet mascot, hands over an orange parcel with a green check mark" width="420" />
</p>

Loop is OmniGet's mascot. Fan art is welcome; the original artwork may not be used commercially or redistributed modified.

<p align="center">
  <a href="https://getomniget.com/download"><b>Download OmniGet</b></a> · <a href="https://getomniget.com">getomniget.com</a> · <a href="LICENSE">GPL-3.0</a> · Made by <a href="https://tonho.wtf/en/projetos/omniget">Antonio Leandro</a> · <a href="https://www.instagram.com/tonhowtf/">@tonhowtf on Instagram</a>
</p>
