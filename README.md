<p align="center">
  <a href="https://getomniget.com"><img src="assets/readme/hero.webp" alt="OmniGet: paste a link, keep the file. Loop, the mascot, catches a download in a folder next to the app window" width="100%" /></a>
</p>

<p align="center">
  <b>A free, open source downloader for Windows, macOS and Linux.</b><br/>
  Videos, music, galleries, torrents and the courses you bought, from <a href="https://getomniget.com/facts">1,000+ sites</a>. Your coding agent can use it too.
</p>

<p align="center">
  <a href="https://getomniget.com/download"><img src="https://img.shields.io/badge/Download_OmniGet-F28500?style=for-the-badge" alt="Download OmniGet" height="38" /></a>
</p>

<p align="center">
  <sub>Windows · macOS · Linux &nbsp;|&nbsp; No account, no ads, no telemetry &nbsp;|&nbsp; GPL-3.0</sub>
</p>

<p align="center">
  <b>English</b>
  · <a href="README.es.md">Español</a>
  · <a href="README.ja.md">日本語</a>
  · <a href="README.pt-BR.md">Português (Brasil)</a>
  · <a href="README.ru.md">Русский</a>
  · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <sub>SPONSOR</sub><br/>
  <a href="https://www.swiftproxy.net/?ref=omniget"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/swiftproxy-dark.png" /><img src="assets/readme/swiftproxy.png" alt="Swiftproxy" height="48" /></picture></a><br/>
  <sub>Residential proxies for web scraping and browser automation. Free testing, and 10% off with the code <b>PROXY90</b>.</sub>
</p>

<p align="center">
  <img src="assets/readme/download.webp" alt="Recording of the app: a link is pasted, the video card appears, 1080p is picked and the download finishes" width="100%" /><br/>
  <sub>Big Buck Bunny in 1080p, from link to finished file. A number in the corner shows where the recording is sped up.</sub>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/releases/latest"><img src="https://img.shields.io/github/v/release/tonhowtf/omniget?style=flat-square&color=F28500&label=release" alt="Latest release" /></a>
  <a href="https://github.com/tonhowtf/omniget/releases"><img src="https://img.shields.io/github/downloads/tonhowtf/omniget/total?style=flat-square&color=2AA845" alt="GitHub Downloads" /></a>
  <a href="https://github.com/tonhowtf/omniget/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/tonhowtf/omniget/ci.yml?branch=main&style=flat-square&label=CI" alt="CI status" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2AA845?style=flat-square" alt="License GPL-3.0" /></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/tonhowtf/omniget"><img src="https://api.scorecard.dev/projects/github.com/tonhowtf/omniget/badge?style=flat-square" alt="OpenSSF Scorecard" /></a>
  <a href="https://discord.gg/jgdxyPy7Vn"><img src="https://img.shields.io/badge/chat-community-5865F2?style=flat-square" alt="Community chat" /></a>
</p>

<a id="the-downloader"></a>

## Paste a link. Keep the file.

- **Video and audio** from YouTube, Instagram, TikTok, X, Reddit, Bilibili, Twitch, Vimeo and every site [yt-dlp](https://github.com/yt-dlp/yt-dlp) supports. Up to 4K, or audio as M4A, MP3, Opus, FLAC and WAV.
- **Courses you bought** on Hotmart or Udemy, in order, with subtitles and documents. Lessons with copy protection are marked and skipped.
- **Galleries, torrents and files.** Whole profiles through gallery-dl, magnet links, direct links in parallel chunks and live streams.
- **A queue that survives a restart**, with resume, retry, speed limit and rules per site.

No link? Type a few words in the same bar and search. Coming from yt-dlp, JDownloader or 4K Video Downloader? [See the comparisons, including where OmniGet loses](https://getomniget.com/benchmark).

### A whole playlist in one go

<p align="center">
  <img src="assets/readme/playlist.webp" alt="Recording of the app: a playlist link is pasted, all 17 films are ticked, the queue starts and runs to the end" width="100%" /><br/>
  <sub>17 open films by Blender in 720p, downloaded from a single link.</sub>
</p>

<a id="connect-in-one-minute"></a>

## Your agent downloads too

<p align="center">
  <img src="assets/readme/agent.webp" alt="Recording: Claude Code is asked for three films and the OmniGet queue downloads all three" width="100%" /><br/>
  <sub>A real run. The terminal is redrawn from Claude Code's own log; OmniGet is a screen recording.</sub>
</p>

With OmniGet open, paste this line into Claude Code, Codex, Gemini CLI, Cursor or any agent that runs commands:

```text
Connect to OmniGet: run curl -s "http://127.0.0.1:47720/connect" and follow the steps.
```

OmniGet comes to the front with the name of the tool and a short code. **Check that it is the code your agent shows**, then click **Allow**.

<a id="you-stay-in-control"></a>

The MCP server runs on your computer and refuses requests from web pages. Each tool gets its own token, and you choose what it may use: downloads, the built-in browser, or the accounts you are logged in to. **Downloads started by an agent run on macOS for now.**

<a id="what-your-agent-can-do"></a><a id="configure-it-by-hand"></a>

[Everything your agent can do](https://getomniget.com/docs/mcp-server) · [Set up by hand](https://getomniget.com/docs/mcp-client) · [Claude Code plugin](https://getomniget.com/docs/claude-plugin)

<a id="control-another-pc"></a>

## Your other PC, one click away

<table>
  <tr>
    <td width="50%"><img src="assets/readme/control-another-pc.webp" alt="The Control another PC screen, with three computers found on the network" /></td>
    <td width="50%"><img src="assets/readme/projects-in-sync.webp" alt="The Projects tab, with folders kept the same on two computers" /></td>
  </tr>
</table>

See and use another computer on your network, with its sound, files and every monitor, and keep the same project on both. The two talk directly: no account, no server in the middle, no time limit. A Linux computer can be controlled in an X11 session only. [How it works](https://getomniget.com/docs/control-another-pc)

<a id="the-canvas"></a>

## A board for your agents

<p align="center">
  <img src="assets/readme/canvas.webp" alt="The Canvas with three agent terminals: one fixed a failing test, one reviewed the fix and asked for another test, and one updated the notes" width="100%" />
</p>

Claude Code, Codex, Gemini CLI, OpenCode or a local model side by side. Draw a cord and two agents can talk.

<a id="tools"></a>

There are also [small tools in the same window](https://getomniget.com/docs/superpowers): converter, captions, screen capture, PDF, music, reader and a cleaner that shows its plan before it runs.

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

- **Windows** may warn about the x64 installer, which is not signed yet. Keep protection enabled. If the source is unclear or the hash differs, do not run the file.
- The **macOS** app is signed with a Developer ID and notarized by Apple. If a copy appears [damaged](https://getomniget.com/docs/troubleshooting#macos-the-app-is-damaged), leave it unopened and unchanged. Download a fresh DMG for your Mac and verify its hash.
- **Linux AppImage** can require FUSE. On Debian or Ubuntu, try the `.deb` if you see a libfuse error.
- **Antivirus** alerts need review. Keep protection enabled. Include the detection name and file version when you [ask for help](SUPPORT.md).

</details>

Still stuck? Read the [support guide](SUPPORT.md) or ask in [public chat](https://getomniget.com/contact#chat). Share your OS, OmniGet version and a redacted error message. Leave out cookies, tokens and private links. [Report vulnerabilities privately](SECURITY.md).

[Command line](https://getomniget.com/docs/cli) · [Build from source](CONTRIBUTING.md#setup) · [FAQ](https://getomniget.com/docs/faq)

### How do I connect Telegram?

Create your own application at [my.telegram.org](https://my.telegram.org/apps). In the OmniGet data folder, create a private `telegram/api.json` file with a numeric `api_id` and a string `api_hash` from Telegram. On macOS and Linux, set the directory permissions to `0700` and the file permissions to `0600`. Keep this file private. Open Telegram in OmniGet to see the exact file path, then retry after saving the file. Reconnect Telegram after replacing the credentials.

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
- Privacy: see the [privacy policy](https://getomniget.com/privacy). OmniGet checks for app updates when it opens. It sends none of your data to other systems unless you ask it to.

## Credits

Built on [yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org/), [gallery-dl](https://github.com/mikf/gallery-dl), [aria2](https://aria2.github.io/), [librqbit](https://github.com/ikatson/rqbit), [grammers](https://github.com/Lonami/grammers), [whisper.cpp](https://github.com/ggml-org/whisper.cpp), [Tauri](https://tauri.app) and [Svelte](https://svelte.dev). Full list with licenses in [THIRD_PARTY.md](THIRD_PARTY.md).

Supported by [Algolia DocSearch](https://docsearch.algolia.com) · [Codacy](https://www.codacy.com) · [Codecov](https://about.codecov.io) · [CodeRabbit](https://www.coderabbit.ai) · [DeepSource](https://deepsource.com) · [Greptile](https://www.greptile.com) · [Qodo](https://www.qodo.ai) · [SonarQube Cloud](https://www.sonarsource.com/products/sonarqube/cloud/) · [Sourcery](https://www.sourcery.ai) · [TestingBot](https://testingbot.com) · [VPSDime](https://vpsdime.com/?utm_source=omniget) · [Weblate](https://weblate.org).

Hosted by [Simafri](https://www.simafri.com/en/managed-vps/): OmniGet's documentation and community services have their own secured managed VPS, offered to the project. Simafri handles the nightly backups, the system updates and the monitoring.

[InstallBuilder](https://installbuilder.com/) gave the project a free license. We have tested it on macOS; Tauri still builds the official installers.

Works well with [nekodrop](https://github.com/zheznanohana/nekodrop): send a finished download from your Windows PC to your iPhone. [More programs](https://getomniget.com/docs/works-with).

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
