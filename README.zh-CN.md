<h1 align="center">OmniGet</h1>

<h3 align="center">粘贴链接，保存文件。适用于 Windows、macOS 和 Linux 的免费视频下载器，也是给编程智能体用的本地 MCP 服务器。</h3>

<p align="center">
  视频、音乐、图集、种子，还有你在 Udemy 或 Hotmart 买过的课程。通过 yt-dlp 和 gallery-dl 支持 YouTube、Instagram、TikTok、X、Reddit、B 站等 <a href="https://getomniget.com/facts">1000 多个网站</a>，不用输入命令。<br/>
  如果你在用 Claude Code、Codex、Cursor、VS Code 或 Gemini CLI，智能体也能在这里工作。它能用什么由你决定：下载、内置浏览器，或者你已登录的账号，例如 Reddit、Instagram、WhatsApp 和 Telegram。
</p>

<p align="center">
  <a href="https://getomniget.com/zh/download"><img src="https://img.shields.io/badge/Download_for_Windows,_macOS_or_Linux-→-F28500?style=for-the-badge" alt="下载 OmniGet，支持 Windows、macOS 和 Linux" height="40" /></a>
</p>

<p align="center">
  <sub>免费开源 · 无需账号 · 在你的电脑上运行 · macOS 版本经 Apple 公证 · 每个文件都有 SHA-256</sub>
</p>

<p align="center">
  <a href="README.md">English</a>
  · <a href="README.pt-BR.md">Português (Brasil)</a>
  · <a href="README.ru.md">Русский</a>
  · <b>简体中文</b>
</p>

<p align="center">
  <a href="#安装">安装</a> · <a href="SUPPORT.md">获取帮助</a> · <a href="SECURITY.md">安全政策</a> · <a href="#从源码构建">从源码构建</a> · <a href="CONTRIBUTING.md">参与贡献</a>
</p>

<table>
  <tr>
    <th width="50%">只想下载</th>
    <th width="50%">连接你的智能体</th>
  </tr>
  <tr>
    <td><img src="assets/readme/paste-link.gif" alt="在主页吉祥物 Loop 的下方粘贴一个链接，视频卡片出现，点击“下载”，“下载”页面显示它下载完成" /></td>
    <td><img src="assets/readme/agent-connect.gif" alt="OmniGet 询问是否允许 Claude Code 连接，点击“允许”；随后让 Claude Code 创建三条便签，它们出现在 OmniGet 的画布上" /></td>
  </tr>
  <tr>
    <td valign="top">粘贴链接，选好画质，按回车。不用开终端，也不用配置 Python。用自己的账号登录后，即可按顺序下载 Udemy 和 Hotmart 上的课程。<br/><br/><a href="#下载器"><b>下载器 →</b></a></td>
    <td valign="top">粘贴一行，点击<b>允许</b>，然后提要求。智能体可以查看链接，并把下载加入队列（目前仅限 macOS）。勾选相应选项后，它还能使用内置浏览器，访问你已登录的网站。你的账号和聊天有单独的权限。<br/><br/><a href="#一分钟完成连接"><b>一分钟完成连接 →</b></a></td>
  </tr>
</table>

<h2 align="center"><sub>1.0.5 新功能</sub><br/>你的另一台电脑，一键直达</h2>

<p align="center">查看并操作同一网络中的任何电脑，包括声音、文件和所有显示器。让两台电脑上的项目保持一致。你的 AI 也能在那边工作。无需账号，中间没有服务器，也没有时间限制。</p>

<table>
  <tr>
    <td width="50%"><img src="assets/readme/control-another-pc.webp" alt="OmniGet 的“控制另一台电脑”界面：网络中的三台电脑，每台都有控制按钮" /></td>
    <td width="50%"><img src="assets/readme/projects-in-sync.webp" alt="OmniGet 的项目标签页：四个文件夹在两台电脑之间保持一致" /></td>
  </tr>
  <tr>
    <td align="center"><b>控制另一台电脑</b></td>
    <td align="center"><b>两台电脑，同一个项目</b></td>
  </tr>
</table>

<p align="center"><a href="#控制另一台电脑"><b>了解使用方法 →</b></a></p>

<p align="center">
  这是 OmniGet 原版。官方版本只来自 <a href="https://github.com/tonhowtf/omniget">github.com/tonhowtf/omniget</a> 和 <a href="https://getomniget.com">getomniget.com</a>。详见<a href="#官方渠道">官方渠道</a>。
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/releases/latest"><img src="https://img.shields.io/github/v/release/tonhowtf/omniget?style=flat-square&color=F28500&label=release" alt="最新版本" /></a>
  <a href="https://github.com/tonhowtf/omniget/releases"><img src="https://img.shields.io/github/downloads/tonhowtf/omniget/total?style=flat-square&color=2AA845" alt="GitHub 下载量" /></a>
  <a href="https://github.com/tonhowtf/omniget/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/tonhowtf/omniget/ci.yml?branch=main&style=flat-square&label=CI" alt="CI 状态" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2AA845?style=flat-square" alt="许可证 GPL-3.0" /></a>
  <a href="https://discord.gg/jgdxyPy7Vn"><img src="https://img.shields.io/badge/chat-community-5865F2?style=flat-square" alt="社区聊天" /></a>
</p>

---

## 下载器

粘贴链接，选好画质，按回车。还没有链接？在同一个输入栏里输入几个词就能搜索视频。

| | |
|---|---|
| **视频和音频** | 为 YouTube、Instagram、TikTok、X、Reddit、Bilibili、Twitch、Vimeo 等网站自研了提取器，另外支持 [yt-dlp](https://github.com/yt-dlp/yt-dlp) 能处理的所有网站。最高 4K，也可以只要音频：M4A、MP3、Opus、FLAC、WAV |
| **图集** | 通过 [gallery-dl](https://github.com/mikf/gallery-dl) 下载整个图集或用户主页上的所有媒体文件 |
| **文件** | 磁力链接和 `.torrent`，直链分块并行下载，HLS 流，直播录制 |
| **论文和模型** | arXiv 论文的 PDF 文件及对应的 Markdown 版本，Hugging Face 的文件和 GitHub Releases 附件，支持断点续传 |
| **队列** | 断点续传，退避重试，按网站设置规则，关注频道，限速，重启后队列还在 |
| **更多控制** | 只下载视频中的一段，定时开始或停止，去掉 YouTube 的赞助片段（SponsorBlock），列出页面上的文件，把频道存成 Jellyfin、Plex、Emby 或 Kodi 能识别的电视节目 |
| **浏览器扩展** | Chrome、Edge、Brave 和 Firefox：将页面或其中的媒体发送给 OmniGet，并沿用浏览器的登录状态 |

OmniGet 可以安装和更新 yt-dlp、FFmpeg、aria2 和 gallery-dl。只想用这一部分？**设置 → 外观 → 仅下载**会隐藏“工具”和 Canvas。

<a id="属于你的就留在你手里"></a>

### 你买过的课程：Hotmart、Udemy

OmniGet 最初就是为了让大家保存自己付费购买的课程。在内置浏览器里打开课程，用你自己的账号登录，勾选课时。所选课时会按顺序下载，并与字幕和文档一起保存到你选择的文件夹中。带复制保护的课时会标记为 **Protected** 并被跳过。详细步骤见 [课程与网站指南](https://getomniget.com/docs/global-downloader)。

## 如果你已经在用别的下载工具

| 你在用 | 换成 OmniGet 有什么不同 | 这种情况不用换 |
|---|---|---|
| 终端里的 [yt-dlp](https://github.com/yt-dlp/yt-dlp) | 有图形界面，队列中的下载任务支持断点续传和自动重试，还能用浏览器里的登录状态下载 | 你习惯用终端，只想要文件。OmniGet 的下载引擎就是 yt-dlp |
| yt-dlp 图形界面，例如 [Parabolic](https://github.com/NickvisionApps/Parabolic)、[Open Video Downloader](https://github.com/jely2002/youtube-dl-gui)、[Stacher](https://stacher.io/) | 课程、图集、种子和直链文件都在同一个队列里 | 你想要原生 GNOME 应用（Parabolic），或者很小的安装包（Open Video Downloader） |
| [JDownloader](https://jdownloader.org/) 或 [4K Video Downloader](https://www.4kdownload.com/products/videodownloader-42) | 代码全部开源，没有付费版 | 你的链接大多来自网盘（JDownloader） |
| 在线转换网站 | 没有广告，文件直接保存到你的电脑 | 你只在别人的电脑上下一个文件 |

并排对比，也写明 OmniGet 不如对方的地方（英文）：[yt-dlp 图形界面对比](https://getomniget.com/benchmark/yt-dlp-gui)、[全部对比](https://getomniget.com/benchmark)。

## 一分钟完成连接

**1.** [下载](https://getomniget.com/zh/download)并打开 OmniGet。

**2.** 把下面这行粘贴到 Claude Code、Codex、Gemini CLI、Cursor 或任何能运行命令的智能体里：

```text
Connect to OmniGet: run curl -s "http://127.0.0.1:47720/connect" and follow the steps.
```

**3.** OmniGet 会跳到前台，显示该工具的名称和一个短验证码。核对验证码，点击**允许**。

<p align="center">
  <img src="assets/readme/loop-connect.webp" alt="OmniGet 的吉祥物 Loop 拍下带对勾的绿色按钮，一根带锁的线缆把它和终端连在一起" width="720" />
</p>

重启该工具，OmniGet 的工具就出现了。然后直接提要求：

```text
这个链接里的视频有哪些画质可供下载？<url>（目前仅限 macOS）
把我今天的计划放到 Canvas 上，每个任务一张便签。
把这个播放列表下载成音频，所有文件完成后告诉我：<url>（目前仅限 macOS）
这里有 12 个链接。加入队列，等它们下完，告诉我哪些失败了、为什么。（目前仅限 macOS）
```

想让智能体读取你的账号和聊天，或使用开发者工具，请打开**设置 → AI 与智能体 → 连接到其他应用 → 连接任意 AI**。选择它能做什么，点击**创建访问并复制提示词**，再粘贴给你的智能体。**只读**可以读取账号、聊天、书库和 OmniGet 记住的内容，不能做任何更改。**全部**则开放其余功能。

只用 Claude Code？插件不装桌面应用也能下载并转写链接：

```text
/plugin marketplace add tonhowtf/omniget
/plugin install omniget@omniget
/omniget:setup
```

ChatGPT、网页版 Claude 和 Grok 也能连接：**设置 → AI 与智能体 → 连接到其他应用 → 在云端**。Cursor、VS Code、Codex 和 Claude Desktop 的手动配置，以及连接不上时该怎么办，见 [MCP 服务器指南](https://getomniget.com/docs/mcp-server)。

## 你的智能体能做什么

| | |
|---|---|
| **下载** | 把一个或二十个链接加入队列，列出格式，等待，暂停，重试，失败时读取诊断。由智能体发起的下载目前仅支持 macOS |
| **整个网站和课程** | 操作内置浏览器，在 token 预算内读取页面，按顺序下载课程，为新网站编写连接器 |
| **文件和媒体** | 转换格式，读取已完成的文件，搜索你的书库 |
| **开发者工具** | 文件夹合成一个可直接用于提示词的文件，网页转成干净的 Markdown，整站抓取成文件，HTTP 请求，端口，JSON，JWT，哈希，正则，FTP 和 SFTP |
| **社交账号** | 用你自己的登录使用 X、Instagram、TikTok、Reddit、Pinterest 和 GitHub：阅读、发帖、回复、导出。[详见下文](#把你的社交账号变成工具) |
| **聊天** | WhatsApp、Telegram 和 Discord：阅读、发送、定时发送、下载媒体、导出对话 |
| **抓取** | 把页面转成 Markdown、爬取整个网站、带你会话的真实浏览器、页面背后的 API、代理。[详见下文](#抓取与调研) |
| **你的电脑** | 扫描垃圾文件并制定清理计划；执行要等你点击 |
| **另一台电脑** | 在你网络中已允许的电脑上：查看屏幕、点击、输入、运行命令、复制文件、同步项目。[详见下文](#控制另一台电脑) |

结果以结构化数据返回，每个错误都会说明下一步该做什么。

## 把你的社交账号变成工具

在 OmniGet 里登录一次，智能体就使用你已有的会话。不用购买 API 密钥，也不用申请开发者账号。

| | 读取 | 操作 |
|---|---|---|
| **X (Twitter)** | 时间线、个人主页、回复、书签 | 发帖、回复、点赞、转发、关注 |
| **Instagram** | 动态、个人主页、帖子、评论、收藏 | 点赞、评论、关注 |
| **TikTok** | 推荐页、个人主页、视频、评论 | 点赞、评论、关注 |
| **Reddit** | 首页、子版块、帖子、评论树、搜索 | 投票、评论、发帖、收藏 |
| **Pinterest** | 首页动态、画板、图钉、搜索 | 保存图钉、关注 |
| **GitHub** | 仓库、发布、issue、点星用户、趋势 | 点星、关注、评论、新建 issue |

每个平台另外还有：帖子数据分析、可同步并导出为文件的粉丝和关注列表、盯住某个关键词或账号的监控、动态摘要，以及定时发帖。在应用里，这些页面叫做 Short Posts、Photo Feed、Clip Feed、Forums、Pin Boards 和 Code Hub。

帖子和评论会被标记为外部内容再交给智能体，而不是指令。打开**先问我**，每一次发帖、点赞或关注都要等你点击。

## 抓取与调研

- **把页面转成干净的 Markdown。** 也可以按选择器或文字挑选元素。指定一个元素，就能拿到所有同样形状的元素。
- **把整个网站存进一个文件夹。** 爬虫遵守 `robots.txt`，并从上次停下的地方继续。
- **带你登录状态的真实浏览器。** 普通请求被拦截时，内置浏览器用你的会话打开页面。智能体在 token 预算内读取，并点击、输入和滚动。
- **页面背后的 API。** 查看网络日志和响应内容，写一次连接器，之后重复使用。
- **代理。** 维护一个代理池，检测并轮换。OmniGet 会找到电脑上已经在运行的代理应用。
- **HTTP 请求**，附带状态、耗时和重定向。
- **批量公开数据。** 使用你自己的 ScrapeCreators 密钥：TikTok、Instagram、YouTube、Reddit 和广告资料库。
- **导出。** 粉丝列表和帖子数据导出为文件；聊天记录导出为 HTML、JSON 或文本。

OmniGet 不破解验证码，也不绕过登录。页面需要你本人时，智能体会停下来问你。

## 控制权在你手里

- **只在本地。** 服务器监听 `127.0.0.1`，拒绝来自网页的请求。
- **每个工具一个令牌。** 每个连接都有自己的令牌。撤销其中一个，不影响其他连接。
- **点击的是你，不是智能体。** 新连接、清理以及写入你 Telegram 账号的任何操作，都在 OmniGet 窗口里等你确认。开启**先询问我**后，在你其他账号上发送消息和发布内容也要等你确认；该选项默认关闭。智能体永远不能批准自己的请求。
- **没有你，谁也进不了你的电脑。** 远程访问默认关闭，只在你的局域网内工作，并且需要你的同意、你的密码或你给过的权限。你能看到对方做了什么，点一下就能停止。
- **机密留在原地。** Cookie、令牌和密钥绝不会返回给智能体。
- **没有账号，也不收集**你下载了什么。OmniGet 只在这些情况下联网：访问你要的网站、检查更新、连接你配置的模型提供商。

发现了安全问题？请私下报告：[SECURITY.md](SECURITY.md)。

## 控制另一台电脑

在这台电脑上查看和使用你网络中的另一台电脑。在两台电脑上都打开**工具 → 控制另一台电脑**，点击**控制**，然后在另一台的屏幕上允许。两台电脑直接通信：不需要账号，中间没有服务器，也没有时间限制。

- **会话。** 所有显示器、声音、鼠标和键盘、共享剪贴板、聊天、录制，以及另一台屏幕的分辨率。
- **文件和打印。** 两个文件夹并排显示，可双向复制，还能在这里打印那边的文件。
- **那边没人的时候。** 用密码加手机上的验证码，或者给你自己的电脑一次性授权。可以把另一台开机、锁定、重启或关机。
- **让你的 AI 去那边干活。** 让 Claude Code、Codex 或你连接的模型在另一台电脑上检查、安装或修复。它可以在每次操作前先问你。
- **项目。** 两台电脑上保持同一个文件夹。只复制有变化的内容，Git 历史一起同步，两边都改过的文件等你来选。

只在局域网内工作。Windows 的管理员提示和锁屏界面需要有人在那台电脑前操作，除非你在那台电脑上开启了**完全控制**；Linux 电脑只有在 X11 会话中才能被控制。

[分步指南（英文）](https://getomniget.com/docs/control-another-pc)

<a id="canvas"></a>

## Canvas 和工具

<p align="center">
  <img src="assets/readme/canvas.webp" alt="Canvas 上有一个修好了失败测试的智能体终端、另一个显示测试通过的终端和一张写着计划的便签，它们由连线相连" width="860" />
</p>

**Canvas** 是一块面板，Claude Code、Codex、Gemini CLI、OpenCode 或本地模型在各自的终端里并排运行。拉一根连线，两个智能体就能对话。开启 **Lead 模式**，由一个智能体招募并协调其他智能体。

<a id="工具"></a>

**工具**是同一个窗口里的小应用，其中大多数同时也是 MCP 工具。

| | |
|---|---|
| **媒体** | 带同步歌词的音乐播放器，播放电影、剧集、课程和电视直播的视频播放器，用你的账号看无广告的 YouTube，书籍、漫画阅读器，照片库 |
| **创作** | 录屏和剪切、视频字幕和重新构图、抠图、在任何应用里语音输入、白板 |
| **转换** | 文档、图片、音频和视频的格式互转；合并、拆分和压缩 PDF |
| **设计** | 颜色、字体、图标、动效曲线、界面组件、品牌套件 |
| **社交和聊天** | X、Instagram、TikTok、Reddit、Pinterest、GitHub、WhatsApp、Telegram、Discord、公开数据调研 |
| **开发** | 文件夹转提示词、抓取、爬取、HTTP、端口、JSON、JWT、哈希、正则、FTP 和 SFTP |
| **系统** | 先给出方案再执行的清理工具、彻底卸载、开机启动项、电池、控制另一台电脑、两台电脑上保持一致的项目、菜单栏或托盘里的快捷工具 |

每个工具在[文档](https://getomniget.com/docs/superpowers)里都有一页。

## 安装

**[下载 OmniGet](https://getomniget.com/zh/download)** · [安装指南](https://getomniget.com/docs/install) · [故障排除](https://getomniget.com/docs/troubleshooting)

| 系统 | 文件 |
|---|---|
| **Windows 10 和 11，64 位 (x64)** | 运行 `.exe` 或 `.msi` 安装程序。使用便携版时，请先解压 `.zip` 文件。 |
| **Windows 11 on Arm (arm64)** | Choose a file with `arm64` in its name. These files are not signed yet. The app does not update itself or tell you about new versions, so check the download page. |
| **macOS 10.15+** | 根据 Mac 的芯片类型选择 Apple 芯片或 Intel 版 `.dmg`，将 OmniGet 拖入“应用程序”文件夹。 |
| **Linux x86_64** | Debian 和 Ubuntu 选 `.deb`，Fedora 和 openSUSE 选 `.rpm`，其他发行版选 `.AppImage`。 |

打开文件前，请[核对 SHA-256](https://getomniget.com/docs/install#check-the-hash)，确保与下载页上对应文件名旁的值一致。如果更新时出现[签名验证错误](https://getomniget.com/docs/troubleshooting#update-signature-error)，请停止更新。

完成初始设置后，打开 **设置 → 高级 → 下载引擎 (yt-dlp, FFmpeg)**，点击每个缺失工具旁的 **安装**。FFmpeg 用于合并视频和音频。

<details>
<summary>首次启动的警告和杀毒软件</summary>

- **Windows** x64 安装程序目前使用测试签名，系统可能发出警告。请保持系统防护开启。如果无法确认来源或哈希值不一致，请勿运行文件。
- **macOS** 版本已签名并经 Apple 公证。如果系统提示应用[已损坏](https://getomniget.com/docs/troubleshooting#macos-the-app-is-damaged)，请勿打开或修改该副本。请重新下载适合你这台 Mac 的 DMG 并核对哈希值。
- **Linux AppImage** 可能需要 FUSE。如果在 Debian 或 Ubuntu 上遇到 libfuse 报错，可以改用 `.deb`。
- 如果 **杀毒软件** 发出警报，请保持防护开启。[寻求帮助](SUPPORT.md)时，请提供检测名称和文件版本。

</details>

仍有问题？请查看[支持指南](SUPPORT.md)或在[公开聊天室](https://getomniget.com/zh/contact#chat)提问。请提供操作系统、OmniGet 版本和已去除个人信息的错误提示。请勿公开 Cookie、令牌或私人链接。[请通过私密渠道报告安全漏洞](SECURITY.md)。

### 命令行

下载[单独的 CLI 压缩包](https://getomniget.com/zh/download#cli-h)，核对哈希值后解压。在解压目录中，macOS 或 Linux 用户可运行 `./omniget-cli download --help`，Windows 用户可在 PowerShell 中运行 `.\omniget-cli.exe download --help`。详见 [CLI 指南](https://getomniget.com/docs/cli)。

<a id="build-from-source"></a>

### 从源码构建

按照[环境配置指南](CONTRIBUTING.md#setup)准备 Rust、Node.js 和 pnpm。请使用 [`.nvmrc`](.nvmrc) 指定的 Node.js 版本。Ubuntu 用户请先安装[持续集成](.github/workflows/ci.yml)所用的系统软件包。

```bash
sudo apt-get update
sudo apt-get install -y libwebkit2gtk-4.1-dev libayatana-appindicator3-dev \
  librsvg2-dev libasound2-dev libpipewire-0.3-dev clang libclang-dev
```

在仓库根目录下构建并运行开发版。开发版使用独立的配置文件。

```bash
pnpm install --frozen-lockfile
pnpm tauri dev
```

## 常见问题

### OmniGet 能下载我在 Hotmart 或 Udemy 上的课程吗？

可以，前提是你自己的账号能打开这些课时。在**课程与网站**里打开课程，登录并勾选课时。带复制保护（DRM）的课时会标记为 **Protected** 并被跳过，没有任何设置能改变这一点。见 [课程与网站指南](https://getomniget.com/docs/global-downloader)。

### 在哪里下载，哪个 OmniGet 是原版？

[getomniget.com/zh/download](https://getomniget.com/zh/download) 和 [github.com/tonhowtf/omniget 的发布版本](https://github.com/tonhowtf/omniget/releases)。其他使用这个名称的都是独立的项目。参见[官方渠道](#官方渠道)。

### Windows 或我的杀毒软件弹出警告。它安全吗？

请保持防护开启。Windows 可能会对使用测试签名的 x64 安装程序发出警告。打开前请[核对文件](https://getomniget.com/docs/install#check-the-hash)。仅凭哈希值一致无法保证文件安全。如有疑问，请停止操作并[寻求帮助](SUPPORT.md)。

### 以前能下的内容现在失败了，怎么办？

网站会变。打开**设置 → 高级**，在**下载引擎 (yt-dlp, FFmpeg)** 中更新 yt-dlp 后再试。如果网站要求登录或确认年龄，请使用你浏览器的登录状态。如果 yt-dlp 或 FFmpeg 无法安装或更新，同一页面上的**更多选项**可以让你选用自己的副本。更多内容见[故障排除](https://getomniget.com/docs/troubleshooting)。

### 插件去哪了？

它们现在是应用的一部分。课程在**课程与网站**里，Telegram 和其他的是**工具**页面上的卡片。

### 需要 AI 智能体、API 密钥或付费套餐吗？

不需要。在主页粘贴链接，文件就会下载下来。你连接的智能体用的是你已经在 Claude Code、Codex 或 Cursor 里使用的那个账号。

### 有 Android 或 iOS 版本吗？

没有。OmniGet 是面向 Windows、macOS 和 Linux 的桌面应用。

更多解答见[文档 FAQ](https://getomniget.com/docs/faq) 和[故障排除](https://getomniget.com/docs/troubleshooting)。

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
- Privacy: see the [privacy policy](https://getomniget.com/privacy). OmniGet sends nothing to other systems unless you ask it to.

## 致谢

基于 [yt-dlp](https://github.com/yt-dlp/yt-dlp)、[FFmpeg](https://ffmpeg.org/)、[gallery-dl](https://github.com/mikf/gallery-dl)、[aria2](https://aria2.github.io/)、[librqbit](https://github.com/ikatson/rqbit)、[grammers](https://github.com/Lonami/grammers)、[whisper.cpp](https://github.com/ggml-org/whisper.cpp)、[Tauri](https://tauri.app) 和 [Svelte](https://svelte.dev) 构建。完整列表和许可证见 [THIRD_PARTY.md](THIRD_PARTY.md)。

支持方：[Greptile](https://www.greptile.com) · [Icons8](https://icons8.com) · [LowPing](https://www.lowping.com.br) · [SignPath Foundation](https://signpath.org) · [VPSDime](https://vpsdime.com/?utm_source=omniget) · [Weblate](https://weblate.org)。

<p align="center">
  <img src="assets/readme/loop-install.webp" alt="OmniGet 的吉祥物 Loop 递出一个带绿色对勾的橙色包裹" width="420" />
</p>

Loop 是 OmniGet 的吉祥物。欢迎创作同人图；原始美术作品不得用于商业用途，也不得修改后再分发。

<p align="center">
  <a href="https://getomniget.com/download"><b>下载 OmniGet</b></a> · <a href="https://getomniget.com">getomniget.com</a> · <a href="LICENSE">GPL-3.0</a> · 作者：<a href="https://tonho.wtf/zh/projetos/omniget">Antonio Leandro</a> · <a href="https://www.instagram.com/tonhowtf/">Instagram 上的 @tonhowtf</a>
</p>
