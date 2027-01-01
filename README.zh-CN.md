<p align="center">
  <a href="https://getomniget.com/zh"><img src="assets/readme/hero.webp" alt="OmniGet：粘贴链接，保存文件。吉祥物 Loop 在应用窗口旁用文件夹接住一个下载" width="100%" /></a>
</p>

<p align="center">
  <b>适用于 Windows、macOS 和 Linux 的免费开源下载器。</b><br/>
  视频、音乐、图集、种子和你买过的课程，支持 <a href="https://getomniget.com/facts">1000 多个网站</a>。你的编程智能体也能用。
</p>

<p align="center">
  <a href="https://getomniget.com/zh/download"><img src="https://img.shields.io/badge/%E4%B8%8B%E8%BD%BD_OmniGet-F28500?style=for-the-badge" alt="下载 OmniGet" height="38" /></a>
</p>

<p align="center">
  <sub>Windows · macOS · Linux &nbsp;|&nbsp; 无需账号，没有广告，没有遥测 &nbsp;|&nbsp; GPL-3.0</sub>
</p>

<p align="center">
  <a href="README.md">English</a>
  · <a href="README.es.md">Español</a>
  · <a href="README.ja.md">日本語</a>
  · <a href="README.pt-BR.md">Português (Brasil)</a>
  · <a href="README.ru.md">Русский</a>
  · <b>简体中文</b>
</p>

<p align="center">
  <sub>赞助商</sub><br/>
  <a href="https://www.swiftproxy.net/?ref=omniget"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/swiftproxy-dark.png" /><img src="assets/readme/swiftproxy.png" alt="Swiftproxy" height="48" /></picture></a><br/>
  <sub>用于网页数据采集和浏览器自动化的住宅代理。可免费试用，使用优惠码 <b>PROXY90</b> 可享 10% 折扣。</sub>
</p>

<p align="center">
  <img src="assets/readme/download.webp" alt="应用录屏：粘贴链接，视频卡片出现，选择 1080p，下载完成" width="100%" /><br/>
  <sub>《Big Buck Bunny》1080p，从链接到文件完成。录屏加速时，角落会标出倍数。</sub>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/releases/latest"><img src="https://img.shields.io/github/v/release/tonhowtf/omniget?style=flat-square&color=F28500&label=release" alt="Latest release" /></a>
  <a href="https://github.com/tonhowtf/omniget/releases"><img src="https://img.shields.io/github/downloads/tonhowtf/omniget/total?style=flat-square&color=2AA845" alt="GitHub Downloads" /></a>
  <a href="https://github.com/tonhowtf/omniget/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/tonhowtf/omniget/ci.yml?branch=main&style=flat-square&label=CI" alt="CI status" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2AA845?style=flat-square" alt="License GPL-3.0" /></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/tonhowtf/omniget"><img src="https://api.scorecard.dev/projects/github.com/tonhowtf/omniget/badge?style=flat-square" alt="OpenSSF Scorecard" /></a>
  <a href="https://discord.gg/jgdxyPy7Vn"><img src="https://img.shields.io/badge/chat-community-5865F2?style=flat-square" alt="Community chat" /></a>
</p>

<a id="下载器"></a>

## 粘贴链接，保存文件。

- **视频和音频**：YouTube、Instagram、TikTok、X、Reddit、B 站、Twitch、Vimeo，以及 [yt-dlp](https://github.com/yt-dlp/yt-dlp) 支持的所有网站。最高 4K，或只要音频：M4A、MP3、Opus、FLAC、WAV。
- **你买过的课程**：Hotmart 或 Udemy，按顺序下载，带字幕和文档。有版权保护的课时会被标记并跳过。
- **图集、种子和文件**：通过 gallery-dl 下载整个主页，还有磁力链接、直链分块并行下载和直播录制。
- **重启也不丢的队列**：断点续传、自动重试、限速和按网站设置的规则。

没有链接？在同一个输入框里输入几个词就能搜索。之前用 yt-dlp、JDownloader 或 4K Video Downloader？[看看对比，包括 OmniGet 不如它们的地方](https://getomniget.com/benchmark)（英文）。

### 一次下载整个播放列表

<p align="center">
  <img src="assets/readme/playlist.webp" alt="应用录屏：粘贴播放列表链接，17 部影片全部勾选，队列开始并全部完成" width="100%" /><br/>
  <sub>17 部 Blender 开放电影，720p，只用一个链接下载。</sub>
</p>

<a id="一分钟完成连接"></a>

## 你的智能体也能下载

<p align="center">
  <img src="assets/readme/agent.webp" alt="录屏：让 Claude Code 下载三部影片，OmniGet 的队列把三部都下载完成" width="100%" /><br/>
  <sub>真实运行。终端画面根据 Claude Code 自己的日志重绘，OmniGet 部分是屏幕录制。</sub>
</p>

打开 OmniGet，把这一行粘贴到 Claude Code、Codex、Gemini CLI、Cursor 或任何能运行命令的智能体：

```text
Connect to OmniGet: run curl -s "http://127.0.0.1:47720/connect" and follow the steps.
```

OmniGet 会跳到前台，显示该工具的名称和一个短验证码。**请核对它与智能体显示的验证码一致**，再点击 **允许**。

MCP 服务器在你的电脑上运行，并拒绝来自网页的请求。每个工具都有自己的令牌，能用什么由你决定：下载、内置浏览器，或你已登录的账号。**由智能体发起的下载目前仅限 macOS。**

[智能体能做的一切](https://getomniget.com/docs/mcp-server) · [手动配置](https://getomniget.com/docs/mcp-client) · [Claude Code 插件](https://getomniget.com/docs/claude-plugin)

<a id="控制另一台电脑"></a>

## 你的另一台电脑，一键直达

<table>
  <tr>
    <td width="50%"><img src="assets/readme/control-another-pc.webp" alt="“控制另一台电脑”界面，显示在网络中找到的三台电脑" /></td>
    <td width="50%"><img src="assets/readme/projects-in-sync.webp" alt="“项目”标签页，文件夹在两台电脑上保持一致" /></td>
  </tr>
</table>

查看并使用局域网里的另一台电脑，包括声音、文件和所有显示器，还能让同一个项目在两台电脑上保持一致。两台电脑直接通信：无需账号，没有中间服务器，没有时间限制。Linux 电脑只有在 X11 会话中才能被控制。[工作原理](https://getomniget.com/docs/control-another-pc)

<a id="canvas"></a>

## 给智能体用的画布

<p align="center">
  <img src="assets/readme/canvas.webp" alt="Canvas 中的三个智能体终端：一个修好了失败的测试，一个审查了修复并要求再加一个测试，还有一个更新了说明" width="100%" />
</p>

Claude Code、Codex、Gemini CLI、OpenCode 或本地模型并排运行。拉一根线，两个智能体就能对话。

<a id="工具"></a>

同一窗口里还有[一些小工具](https://getomniget.com/docs/superpowers)：格式转换、字幕、截屏录屏、PDF、音乐、阅读器，以及运行前先给你看计划的清理工具。

## 安装

**[下载 OmniGet](https://getomniget.com/zh/download)** · [安装指南](https://getomniget.com/docs/install) · [故障排除](https://getomniget.com/docs/troubleshooting)

| 系统 | 文件 |
|---|---|
| **Windows 10 和 11，64 位 (x64)** | 运行 `.exe` 或 `.msi` 安装程序。使用便携版时，请先解压 `.zip` 文件。 |
| **Windows 11 on Arm（arm64）** | 选择文件名中带 `arm64` 的文件。这些文件尚未签名。应用不会自动更新，也不会提示新版本，请留意下载页面。 |
| **macOS 10.15+** | 根据 Mac 的芯片类型选择 Apple 芯片或 Intel 版 `.dmg`，将 OmniGet 拖入“应用程序”文件夹。 |
| **Linux x86_64** | Debian 和 Ubuntu 选 `.deb`，Fedora 和 openSUSE 选 `.rpm`，其他发行版选 `.AppImage`。 |

打开文件前，请[核对 SHA-256](https://getomniget.com/docs/install#check-the-hash)，确保与下载页上对应文件名旁的值一致。如果更新时出现[签名验证错误](https://getomniget.com/docs/troubleshooting#update-signature-error)，请停止更新。

完成初始设置后，打开 **设置 → 高级 → 下载引擎 (yt-dlp, FFmpeg)**，点击每个缺失工具旁的 **安装**。FFmpeg 用于合并视频和音频。

<details>
<summary>首次启动的警告和杀毒软件</summary>

- **Windows** x64 安装程序目前尚未签名，系统可能发出警告。请保持系统防护开启。如果无法确认来源或哈希值不一致，请勿运行文件。
- **macOS** 版本已签名并经 Apple 公证。如果系统提示应用[已损坏](https://getomniget.com/docs/troubleshooting#macos-the-app-is-damaged)，请勿打开或修改该副本。请重新下载适合你这台 Mac 的 DMG 并核对哈希值。
- **Linux AppImage** 可能需要 FUSE。如果在 Debian 或 Ubuntu 上遇到 libfuse 报错，可以改用 `.deb`。
- 如果 **杀毒软件** 发出警报，请保持防护开启。[寻求帮助](SUPPORT.md)时，请提供检测名称和文件版本。

</details>

仍有问题？请查看[支持指南](SUPPORT.md)或在[公开聊天室](https://getomniget.com/zh/contact#chat)提问。请提供操作系统、OmniGet 版本和已去除个人信息的错误提示。请勿公开 Cookie、令牌或私人链接。[请通过私密渠道报告安全漏洞](SECURITY.md)。

[命令行](https://getomniget.com/docs/cli) · [从源码构建](CONTRIBUTING.md#setup) · [常见问题](https://getomniget.com/docs/faq)

## 官方渠道

OmniGet 只在以下地方发布，别处没有：

| | |
|---|---|
| **源代码和发布版本** | [github.com/tonhowtf/omniget](https://github.com/tonhowtf/omniget) |
| **官网和下载** | [getomniget.com](https://getomniget.com)，中文站：[getomniget.com/zh/](https://getomniget.com/zh/) |
| **Homebrew** | `tonhowtf/tap` |
| **社区** | [getomniget.com/community](https://getomniget.com/community) |
| **作者** | Antonio Leandro：[GitHub](https://github.com/tonhowtf) · [Instagram](https://www.instagram.com/tonhowtf/) · [X](https://x.com/tonhowtf) |

原版的应用标识符是 `wtf.tonho.omniget`，每个官方文件都与[下载页面](https://getomniget.com/zh/download)上的 SHA-256 列表一致。

根据 GPL-3.0，分叉是合法的，也受欢迎，但它们是独立的项目。使用 OmniGet 名称、却把你引向其他仓库的网站、商店页面或软件包，都不是我们的。这包括域名 `omniget.cn` 和地址 `OpenSelena/omniget`，后者现在打开的是另一个项目。[getomniget.com/zh/forks](https://getomniget.com/zh/forks) 说明了它们的区别。

## 合理使用

OmniGet 只下载你自己的会话本来就能打开的内容。它不绕过 DRM，不破解付费墙，也不共享账号凭据。它用于个人备份和你有权保存的内容；版权和各平台的条款由你自己负责。平台方请看 [PLATFORM-OWNERS.md](PLATFORM-OWNERS.md)。

## 参与贡献

[贡献指南](CONTRIBUTING.md) · [架构](ARCHITECTURE.md) · [治理](GOVERNANCE.md) · [获取帮助](SUPPORT.md) · [安全策略](SECURITY.md) · [行为准则](CODE_OF_CONDUCT.md) · [更新日志](CHANGELOG.md) · [媒体资料包](MEDIA-KIT.md)

界面由志愿者在 [Hosted Weblate](https://hosted.weblate.org/engage/omniget/) 上翻译，Hosted Weblate 把 OmniGet 作为自由软件项目免费托管。在那里选择你的语言，直接在浏览器里翻译。

<p align="center">
  <a href="https://hosted.weblate.org/engage/omniget/"><img src="https://hosted.weblate.org/widget/omniget/frontend-json/svg-badge.svg" alt="Hosted Weblate 上的翻译状态" /></a>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/graphs/contributors"><img src="https://contrib.rocks/image?repo=tonhowtf/omniget&max=48" alt="为 OmniGet 做出贡献的人" /></a>
</p>

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

- Authors and approvers: [Antonio Leandro](https://github.com/tonhowtf). Every release is approved by hand before it is signed.
- Reviewers: pull requests from contributors are reviewed by the author before they are merged.
- Signed binaries are built by GitHub Actions from github.com/tonhowtf/omniget only.
- Privacy: see the [privacy policy](https://getomniget.com/privacy). OmniGet checks for app updates when it opens. It sends none of your data to other systems unless you ask it to.

## 致谢

基于 [yt-dlp](https://github.com/yt-dlp/yt-dlp)、[FFmpeg](https://ffmpeg.org/)、[gallery-dl](https://github.com/mikf/gallery-dl)、[aria2](https://aria2.github.io/)、[librqbit](https://github.com/ikatson/rqbit)、[grammers](https://github.com/Lonami/grammers)、[whisper.cpp](https://github.com/ggml-org/whisper.cpp)、[Tauri](https://tauri.app) 和 [Svelte](https://svelte.dev) 构建。完整列表和许可证见 [THIRD_PARTY.md](THIRD_PARTY.md)。

支持方：[Algolia DocSearch](https://docsearch.algolia.com) · [Codacy](https://www.codacy.com) · [Codecov](https://about.codecov.io) · [CodeRabbit](https://www.coderabbit.ai) · [DeepSource](https://deepsource.com) · [Greptile](https://www.greptile.com) · [Qodo](https://www.qodo.ai) · [SonarQube Cloud](https://www.sonarsource.com/products/sonarqube/cloud/) · [Sourcery](https://www.sourcery.ai) · [TestingBot](https://testingbot.com) · [VPSDime](https://vpsdime.com/?utm_source=omniget) · [Weblate](https://weblate.org)。

由 [Simafri](https://www.simafri.com/en/managed-vps/) 提供托管：OmniGet 的文档和社区服务运行在一台专用的安全托管 VPS 上，由 Simafri 赞助给本项目。Simafri 负责每晚备份、系统更新和监控。

[InstallBuilder](https://installbuilder.com/) 为本项目提供了免费许可证。我们已在 macOS 上测试过；官方安装包仍由 Tauri 构建。

搭配使用：[nekodrop](https://github.com/zheznanohana/nekodrop) 可以把下载好的文件从 Windows 电脑发送到 iPhone。[更多程序](https://getomniget.com/docs/works-with)。

<p align="center">
  <img src="assets/readme/loop-install.webp" alt="OmniGet 的吉祥物 Loop 递出一个带绿色对勾的橙色包裹" width="420" />
</p>

Loop 是 OmniGet 的吉祥物。欢迎创作同人图；原始美术作品不得用于商业用途，也不得修改后再分发。

<p align="center">
  <a href="https://getomniget.com/download"><b>下载 OmniGet</b></a> · <a href="https://getomniget.com">getomniget.com</a> · <a href="LICENSE">GPL-3.0</a> · 作者：<a href="https://tonho.wtf/zh/projetos/omniget">Antonio Leandro</a> · <a href="https://www.instagram.com/tonhowtf/">Instagram 上的 @tonhowtf</a>
</p>
