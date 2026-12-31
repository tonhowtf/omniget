<h1 align="center">OmniGet</h1>

<h3 align="center">Paste a link, keep the file. A free video downloader for Windows, macOS and Linux, and a local MCP server for your coding agent.</h3>

<p align="center">
  Videos, music, photo galleries, torrents and the courses you bought on Udemy or Hotmart. YouTube, Instagram, TikTok, X, Reddit, Bilibili and <a href="https://getomniget.com/facts">1,000+ sites</a> through yt-dlp and gallery-dl, with no command to type.<br/>
  If you use Claude Code, Codex, Cursor, VS Code or Gemini CLI, your agent works here too. You choose what it may use: downloads, the built-in browser, or the accounts you are logged in to, such as Reddit, Instagram, WhatsApp and Telegram.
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

<p align="center">
  <a href="#install">Install</a> · <a href="SUPPORT.md">Get help</a> · <a href="SECURITY.md">Security</a> · <a href="#build-from-source">Build from source</a> · <a href="CONTRIBUTING.md">Contribute</a>
</p>

<table>
  <tr>
    <th width="50%">Just download</th>
    <th width="50%">Connect your agent</th>
  </tr>
  <tr>
    <td><img src="assets/readme/paste-link.gif" alt="A link is pasted on the Home screen, under Loop the mascot; the video card appears, Download is clicked and the Downloads page shows it finish" /></td>
    <td><img src="assets/readme/agent-connect.gif" alt="OmniGet asks whether Claude Code may connect and Allow is clicked; then Claude Code is asked for three notes and they appear on the OmniGet canvas" /></td>
  </tr>
  <tr>
    <td valign="top">Paste a link, pick a quality, press Enter. No terminal or Python setup needed. Courses from Udemy or Hotmart come down in order, with your own login.<br/><br/><a href="#the-downloader"><b>The downloader →</b></a></td>
    <td valign="top">Paste one line, click <b>Allow</b>, then ask. The agent checks links and queues downloads (on macOS for now). Tick a box and it also uses the built-in browser, with the pages you are logged in to. Your accounts and chats have a permission of their own.<br/><br/><a href="#connect-in-one-minute"><b>Connect in one minute →</b></a></td>
  </tr>
</table>

<h2 align="center"><sub>New in 1.0.5</sub><br/>Your other PC, one click away</h2>

<p align="center">See and use any computer on your network, with its sound, files and every monitor. Keep the same project on both. Your AI can work there too. No account, no server in the middle, no time limit.</p>

<table>
  <tr>
    <td width="50%"><img src="assets/readme/control-another-pc.webp" alt="The Control another PC screen in OmniGet, with three computers of the network and a Control button on each" /></td>
    <td width="50%"><img src="assets/readme/projects-in-sync.webp" alt="The Projects tab in OmniGet, with four folders kept the same on two computers" /></td>
  </tr>
  <tr>
    <td align="center"><b>Control another PC</b></td>
    <td align="center"><b>The same project on both</b></td>
  </tr>
</table>

<p align="center"><a href="#control-another-pc"><b>See how it works →</b></a></p>

<p align="center">
  This is the original OmniGet. Official builds come only from <a href="https://github.com/tonhowtf/omniget">github.com/tonhowtf/omniget</a> and <a href="https://getomniget.com">getomniget.com</a>. See <a href="#official-channels">official channels</a>.
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/releases/latest"><img src="https://img.shields.io/github/v/release/tonhowtf/omniget?style=flat-square&color=F28500&label=release" alt="Latest release" /></a>
  <a href="https://github.com/tonhowtf/omniget/releases"><img src="https://img.shields.io/github/downloads/tonhowtf/omniget/total?style=flat-square&color=2AA845" alt="GitHub Downloads" /></a>
  <a href="https://github.com/tonhowtf/omniget/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/tonhowtf/omniget/ci.yml?branch=main&style=flat-square&label=CI" alt="CI status" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2AA845?style=flat-square" alt="License GPL-3.0" /></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/tonhowtf/omniget"><img src="https://api.scorecard.dev/projects/github.com/tonhowtf/omniget/badge?style=flat-square" alt="OpenSSF Scorecard" /></a>
  <a href="https://discord.gg/jgdxyPy7Vn"><img src="https://img.shields.io/badge/chat-community-5865F2?style=flat-square" alt="Community chat" /></a>
</p>

---

## The downloader

Paste a link, pick a quality, press Enter. No link yet? Type a few words in the same bar to search videos.

| | |
|---|---|
| **Video and audio** | Own extractors for YouTube, Instagram, TikTok, X, Reddit, Bilibili, Twitch, Vimeo and more, plus every site [yt-dlp](https://github.com/yt-dlp/yt-dlp) supports. Up to 4K, or audio as M4A, MP3, Opus, FLAC, WAV |
| **Galleries** | Whole galleries and profiles through [gallery-dl](https://github.com/mikf/gallery-dl) |
| **Files** | Magnet links and `.torrent`, direct links in parallel chunks, HLS streams, live recordings |
| **Papers and models** | arXiv PDFs with a Markdown copy, Hugging Face files and GitHub release assets, with resume |
| **The queue** | Resume, retry with backoff, rules per site, followed channels, a speed limit, survives a restart |
| **Fine control** | Download only a section of a video, start later or stop at a set time, remove SponsorBlock segments on YouTube, list the files on a page, save a channel as a show for Jellyfin, Plex, Emby or Kodi |
| **Browser extension** | Chrome, Edge, Brave and Firefox: send a page or its media to OmniGet with your login |

OmniGet can install and update yt-dlp, FFmpeg, aria2 and gallery-dl. Only want this part? **Settings → Appearance → Downloads only** hides Tools and the Canvas.

<a id="keep-what-is-yours"></a>

### Courses you bought: Hotmart, Udemy

OmniGet started as a way to keep the courses people had paid for. Open the course in the built-in browser, sign in with your own account and tick the lessons. They come down in order, with subtitles and documents, into a folder you choose. Lessons with copy protection are marked **Protected** and skipped. Step by step in the [Courses & Sites guide](https://getomniget.com/docs/global-downloader).

## Coming from another downloader

| You use | What changes with OmniGet | Stay where you are if |
|---|---|---|
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) in a terminal | A window, a queue that resumes and retries, downloads with your browser login | You live in the terminal and only want files. yt-dlp is the engine OmniGet runs on |
| A yt-dlp GUI, such as [Parabolic](https://github.com/NickvisionApps/Parabolic), [Open Video Downloader](https://github.com/jely2002/youtube-dl-gui) or [Stacher](https://stacher.io/) | Courses, photo galleries, torrents and direct files go in the same queue | You want a native GNOME app (Parabolic) or a very small installer (Open Video Downloader) |
| [JDownloader](https://jdownloader.org/) or [4K Video Downloader](https://www.4kdownload.com/products/videodownloader-42) | All the code is open, and there is no paid plan | Most of your links come from file hosts (JDownloader) |
| A website that converts links | No ads, and the file goes straight to your computer | You need one file on a computer that is not yours |

Side by side, including where OmniGet loses: [yt-dlp GUIs compared](https://getomniget.com/benchmark/yt-dlp-gui) and [every comparison](https://getomniget.com/benchmark).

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
Which qualities can I download from this link? <url> (macOS for now)
Put my plan for today on the Canvas, one note per task.
Download this playlist as audio and tell me when every file is done: <url> (macOS for now)
Here are 12 links. Queue them, wait, and tell me which failed and why. (macOS for now)
```

To let the agent read your accounts and chats, or use the developer tools, open **Settings → AI & agents → Connect to other apps → Connect any AI**. Choose what it can do, click **Create access and copy prompt** and paste it in your agent. **Read only** lets it read your accounts, chats, library and what OmniGet remembers, and change nothing. **Everything** opens the rest.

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
| **Social accounts** | X, Instagram, TikTok, Reddit, Pinterest and GitHub with your own login: read, post, reply, export. [More below](#your-social-accounts-as-tools) |
| **Chats** | WhatsApp, Telegram and Discord: read, send, schedule a message, download media, export a conversation |
| **Scraping** | A page as Markdown, a whole site crawled, a real browser with your session, the API behind a page, proxies. [More below](#scraping-and-research) |
| **Your computer** | Scan for junk and plan a cleanup; running it waits for your click |
| **Another PC** | On a computer of your network that allowed it: look at the screen, click, type, run commands, copy files, sync a project. [More below](#control-another-pc) |

Results come back as structured data, and every error says what to do next.

## Your social accounts, as tools

Sign in once inside OmniGet and your agent uses the session you already have. There is no API key to buy and no developer account to request.

| | Read | Act |
|---|---|---|
| **X (Twitter)** | Timeline, profiles, replies, bookmarks | Post, reply, like, repost, follow |
| **Instagram** | Feed, profiles, posts, comments, saved | Like, comment, follow |
| **TikTok** | For You, profiles, videos, comments | Like, comment, follow |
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
- **Nobody gets into your computer without you.** Remote access starts off, works only on your local network and needs your OK, your password or a permission you gave. You see what is done and stop it with one click.
- **Secrets stay put.** Cookies, tokens and keys are never returned to an agent.
- **No account, no telemetry** about what you download. OmniGet goes online for the sites you ask for, for updates, and for the model provider you configured.

Found a security problem? Report it in private: [SECURITY.md](SECURITY.md).

## Control another PC

See and use another computer on your network from the one you are on. Open **Tools → Control another PC** on both, click **Control** and allow it on the other screen. The two computers talk directly, with no account, no server in the middle and no time limit.

- **The session.** Every monitor, sound, mouse and keyboard, shared clipboard, chat, recording, and the resolution of the other screen.
- **Files and printing.** Two folders side by side, copies in both directions, and printing here a file that is there.
- **When nobody is there.** A password with a code from your phone, or a permission given once to your own computers. Turn the other one on, lock it, restart it or turn it off.
- **Your AI, over there.** Ask Claude Code, Codex or the model you connected to check, install or fix something on the other computer. It can ask you before each action.
- **Projects.** The same folder on both computers. Only what changed is copied, Git history goes along, and a file changed on both sides waits for your choice.

It works on the local network only. Administrator prompts and the Windows lock screen need someone at that computer, unless you turn on **Full control** there. Also, a Linux computer can be controlled in an X11 session only.

[Step-by-step guide](https://getomniget.com/docs/control-another-pc)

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
| **System** | A cleaner that shows a plan before it runs, a real uninstaller, startup items, battery, control of another PC, projects kept the same on two computers, quick tools in the menu bar or tray |

Each one has a page in the [docs](https://getomniget.com/docs/superpowers).

## Install

**[Download OmniGet](https://getomniget.com/download)** · [Installation guide](https://getomniget.com/docs/install) · [Troubleshooting](https://getomniget.com/docs/troubleshooting)

| System | File |
|---|---|
| **Windows 10 and 11, 64-bit (x64)** | Run the `.exe` or `.msi` installer, or extract the portable `.zip` first. |
| **Windows 11 on Arm (arm64)** | Choose a file with `arm64` in its name. These files are not signed yet. The app does not update itself or tell you about new versions, so check the download page. |
| **macOS 10.15+** | Choose the Apple Silicon or Intel `.dmg` for your Mac. Drag OmniGet into Applications. |
| **Linux x86_64** | Choose `.deb` for Debian or Ubuntu, `.rpm` for Fedora or openSUSE, or `.AppImage` for other distributions. |

Before opening the file, [check its SHA-256](https://getomniget.com/docs/install#check-the-hash) against the value beside that filename on the download page. If the updater reports a [signature error](https://getomniget.com/docs/troubleshooting#update-signature-error), stop the update.

After setup, open **Settings → Advanced → Download engine (yt-dlp, FFmpeg)**. Click **Install** next to each missing tool. FFmpeg joins video and audio.

<details>
<summary>First launch warnings and antivirus</summary>

- **Windows** may warn about the x64 installer, which still carries a test signature. Keep protection enabled. If the source is unclear or the hash differs, do not run the file.
- The **macOS** app is signed with a Developer ID and notarized by Apple. If a copy appears [damaged](https://getomniget.com/docs/troubleshooting#macos-the-app-is-damaged), leave it unopened and unchanged. Download a fresh DMG for your Mac and verify its hash.
- **Linux AppImage** can require FUSE. On Debian or Ubuntu, try the `.deb` if you see a libfuse error.
- **Antivirus** alerts need review. Keep protection enabled. Include the detection name and file version when you [ask for help](SUPPORT.md).

</details>

Still stuck? Read the [support guide](SUPPORT.md) or ask in [public chat](https://getomniget.com/contact#chat). Share your OS, OmniGet version and a redacted error message. Leave out cookies, tokens and private links. [Report vulnerabilities privately](SECURITY.md).

### Command line

Download the separate [CLI archive](https://getomniget.com/download#cli-h), verify it and extract it. In that folder, run `./omniget-cli download --help` on macOS or Linux, or `.\omniget-cli.exe download --help` in Windows PowerShell. See the [CLI guide](https://getomniget.com/docs/cli).

### Build from source

Follow the [setup guide](CONTRIBUTING.md#setup) for Rust, Node.js and pnpm. Use the Node.js version in [`.nvmrc`](.nvmrc). On Ubuntu, install the system packages used by [CI](.github/workflows/ci.yml) first.

```bash
sudo apt-get update
sudo apt-get install -y libwebkit2gtk-4.1-dev libayatana-appindicator3-dev \
  librsvg2-dev libasound2-dev libpipewire-0.3-dev clang libclang-dev
```

From the repository root, build and run the development app in its own profile.

```bash
pnpm install --frozen-lockfile
pnpm tauri dev
```

## FAQ

### Can OmniGet download my Hotmart or Udemy course?

Yes, the lessons your own account can open. Open the course under **Courses & Sites**, sign in and tick the lessons. Lessons with copy protection (DRM) are marked **Protected** and skipped, and no setting changes that. See the [Courses & Sites guide](https://getomniget.com/docs/global-downloader).

### Where do I download it, and which OmniGet is the original?

[getomniget.com/download](https://getomniget.com/download) and the [releases of github.com/tonhowtf/omniget](https://github.com/tonhowtf/omniget/releases). Anything else that uses the name is a separate project. See [Official channels](#official-channels).

### Windows or my antivirus shows a warning. Is it safe?

Keep protection enabled. Windows may warn about the x64 installer, which still carries a test signature. [Verify the file](https://getomniget.com/docs/install#check-the-hash) before opening it. A matching hash alone cannot guarantee safety. If in doubt, stop and [ask for help](SUPPORT.md).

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
- Signed binaries are built by GitHub Actions from github.com/tonhowtf/omniget only.
- Privacy: see the [privacy policy](https://getomniget.com/privacy). OmniGet sends nothing to other systems unless you ask it to.

## Credits

Built on [yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org/), [gallery-dl](https://github.com/mikf/gallery-dl), [aria2](https://aria2.github.io/), [librqbit](https://github.com/ikatson/rqbit), [grammers](https://github.com/Lonami/grammers), [whisper.cpp](https://github.com/ggml-org/whisper.cpp), [Tauri](https://tauri.app) and [Svelte](https://svelte.dev). Full list with licenses in [THIRD_PARTY.md](THIRD_PARTY.md).

Supported by [Greptile](https://www.greptile.com) · [Icons8](https://icons8.com) · [LowPing](https://www.lowping.com.br) · [SignPath Foundation](https://signpath.org) · [TestingBot](https://testingbot.com) · [VPSDime](https://vpsdime.com/?utm_source=omniget) · [Weblate](https://weblate.org).

This project is tested with BrowserStack

Open source programs we have applied to: [Snyk](https://snyk.io) · [BugSnag](https://www.bugsnag.com).

<p align="center">
  <a href="https://www.bugsnag.com"><img src="assets/readme/bugsnag.svg" alt="BugSnag" height="40" /></a>
</p>

<p align="center">
  <img src="assets/readme/loop-install.webp" alt="Loop, the OmniGet mascot, hands over an orange parcel with a green check mark" width="420" />
</p>

Loop is OmniGet's mascot. Fan art is welcome; the original artwork may not be used commercially or redistributed modified.

<p align="center">
  <a href="https://getomniget.com/download"><b>Download OmniGet</b></a> · <a href="https://getomniget.com">getomniget.com</a> · <a href="LICENSE">GPL-3.0</a> · Made by <a href="https://tonho.wtf/en/projetos/omniget">Antonio Leandro</a> · <a href="https://www.instagram.com/tonhowtf/">@tonhowtf on Instagram</a>
</p>
