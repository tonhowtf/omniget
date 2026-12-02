<h1 align="center">OmniGet</h1>

<p align="center">
  <a href="README.md">English</a>
  · <a href="README.pt-BR.md">Português (Brasil)</a>
  · <a href="README.ru.md">Русский</a>
  · <b>简体中文</b>
</p>

<p align="center">
  <a href="https://getomniget.com"><img src="assets/readme/loop-mcp-hero.gif" alt="OmniGet 的吉祥物 Loop 骑着一个橙色插头飞行，线缆连到三个终端窗口" width="820" /></a>
</p>

<h3 align="center">给编程智能体用的本地 MCP 服务器。任何链接都能下的下载器。一个免费应用。</h3>

<p align="center">
  连接 Claude Code、Codex、Cursor、VS Code 或 Gemini CLI，你的智能体就在你自己的电脑上、用你自己已登录的账号工作。<br/>
  它本身也是一个下载器：粘贴链接，视频、音乐、种子或你买过的课程就保存下来了。
</p>

<p align="center">
  <a href="https://getomniget.com/download"><img src="https://img.shields.io/badge/Download_for_Windows,_macOS_or_Linux-→-F28500?style=for-the-badge" alt="下载 OmniGet，支持 Windows、macOS 和 Linux" height="40" /></a>
</p>

<p align="center">
  <sub>免费开源 · 无需账号 · 在你的电脑上运行 · macOS 版本经 Apple 公证 · 每个文件都有 SHA-256</sub>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/releases/latest"><img src="https://img.shields.io/github/v/release/tonhowtf/omniget?style=flat-square&color=F28500&label=release" alt="最新版本" /></a>
  <a href="https://github.com/tonhowtf/omniget/stargazers"><img src="https://img.shields.io/github/stars/tonhowtf/omniget?style=flat-square&color=F28500" alt="GitHub 星标" /></a>
  <a href="https://github.com/tonhowtf/omniget/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/tonhowtf/omniget/ci.yml?branch=main&style=flat-square&label=CI" alt="CI 状态" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2AA845?style=flat-square" alt="许可证 GPL-3.0" /></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/tonhowtf/omniget"><img src="https://api.scorecard.dev/projects/github.com/tonhowtf/omniget/badge?style=flat-square" alt="OpenSSF Scorecard" /></a>
  <a href="https://hosted.weblate.org/engage/omniget/"><img src="https://hosted.weblate.org/widget/omniget/frontend-json/svg-badge.svg" alt="翻译状态" /></a>
  <a href="https://glama.ai/mcp/servers/tonhowtf/omniget"><img src="https://glama.ai/mcp/servers/tonhowtf/omniget/badges/score.svg" alt="Glama 上的 OmniGet MCP 服务器" height="20" /></a>
  <a href="https://discord.gg/jgdxyPy7Vn"><img src="https://img.shields.io/badge/chat-community-5865F2?style=flat-square" alt="社区聊天" /></a>
</p>

<p align="center">
  支持方：<a href="https://www.coderabbit.ai">CodeRabbit</a> · <a href="https://www.greptile.com">Greptile</a> · <a href="https://icons8.com">Icons8</a> · <a href="https://www.lowping.com.br">LowPing</a> · <a href="https://signpath.org">SignPath</a> · <a href="https://squarecloud.app">Square Cloud</a>
</p>

<p align="center">
  这是 OmniGet 原版。官方版本只来自本仓库和 <a href="https://getomniget.com">getomniget.com</a>。详见<a href="#官方渠道">官方渠道</a>。
</p>

<p align="center">
  <a href="#一分钟完成连接">连接智能体</a> · <a href="#你的智能体能做什么">智能体工具</a> · <a href="#控制权在你手里">安全</a> · <a href="#canvas">Canvas</a> · <a href="#下载器">下载器</a> · <a href="#属于你的就留在你手里">课程</a> · <a href="#工具">工具</a> · <a href="#安装">安装</a> · <a href="#常见问题">FAQ</a> · <a href="#官方渠道">官方渠道</a>
</p>

https://github.com/user-attachments/assets/35f10eaa-8035-4844-9a1d-efb097be1f9a

---

- **一个本地 MCP 服务器，代替十个。** 粘贴一行命令、点一次按钮，即可连接 Claude Code、Codex、Cursor、VS Code 或 Gemini CLI。
- **使用你自己的会话，不走云端。** 所有功能都在轻量的 Rust/Tauri 应用中于 `127.0.0.1` 本地运行——你的 Cookie、令牌和文件都留在硬盘上。
- **控制权始终在你手里。** 每个工具独立令牌、按需勾选权限，破坏性操作必须在 OmniGet 窗口里由你明确批准。
- **内置完整的原生下载器。** 粘贴链接或用浏览器扩展下载视频、音频、图集、BT 种子和你买过的课程——只想下载时，一键开启**只留下载**模式。

---

## 两种用法

<table>
  <tr>
    <th width="50%">连接你的智能体</th>
    <th width="50%">只想下载</th>
  </tr>
  <tr>
    <td><img src="assets/readme/agent-download.gif" alt="智能体让 OmniGet 下载 Internet Archive 上的两部影片；下载页面显示它们从排队到完成" /></td>
    <td><img src="assets/readme/paste-link.gif" alt="在主页粘贴一个链接，视频卡片出现，点击“下载视频”，“下载”页面显示它下载完成" /></td>
  </tr>
  <tr>
    <td valign="top">粘贴一行就能连接 Claude Code、Codex、Cursor、VS Code 或 Gemini CLI。智能体可以下载、转写、读取需要登录的页面和你的聊天。新的连接和清理操作会在 OmniGet 窗口里等你点击确认。<br/><br/><a href="#一分钟完成连接"><b>一分钟完成连接 →</b></a></td>
    <td valign="top">粘贴链接，选好画质，按回车。视频、音频、图集、种子和你买过的课程都能下。不用开终端，不用装 Python，也不用再装别的。<br/><br/><a href="#下载器"><b>下载器 →</b></a></td>
  </tr>
</table>

84 秒看完整个应用：

https://github.com/user-attachments/assets/35f10eaa-8035-4844-9a1d-efb097be1f9a

---

## 一分钟完成连接

<p align="center">
  <img src="assets/readme/loop-connect.webp" alt="Loop 拍下带对勾的绿色按钮，一根带锁的线缆把它和终端连在一起" width="820" />
</p>

**1.** 打开 OmniGet。

**2.** 把下面这行粘贴到 Claude Code、Codex、Gemini CLI、Cursor 或任何能运行命令的智能体里：

```text
连接到 OmniGet：运行 curl -s "http://127.0.0.1:47720/connect"，然后按步骤操作。
```

**3.** OmniGet 会跳到前台，显示该工具的名称和一个短验证码。核对验证码，点击**允许**。

OmniGet 会把自己的服务器和一个专属令牌写进该工具自己的配置。重启该工具，OmniGet 的工具就出现了。更喜欢点按钮？在**设置 → AI 与智能体 → 连接到其他应用**里也能完成同样的事：给 AI 起个名字，选择它能做什么，然后复制提示词。同一个表单还能连接运行在云端的 AI，例如 ChatGPT、网页版 Claude 或 Grok：选择**在云端**即可。

<p align="center">
  <img src="assets/readme/mcp-connect.webp" alt="设置中的“连接到其他应用”部分：AI 的名称、“在这台电脑上”或“在云端”、它能做什么，以及一个创建访问并复制提示词的按钮" width="860" />
</p>

只用 Claude Code？插件三条命令就能装好，不装桌面应用也能下载并转写链接。最后一条会在缺少时安装 yt-dlp 和 FFmpeg：

```text
/plugin marketplace add tonhowtf/omniget
/plugin install omniget@omniget
/omniget:setup
```

然后直接提要求：

```text
把这个播放列表下载成音频，所有文件完成后告诉我：<url>
这里有 12 个链接。加入队列，等它们下完，告诉我哪些失败了、为什么。
把这个文件夹合成一个可以粘贴进提示词的文件，不超过 5 万 token。
谁在占用 3000 端口？把它停掉。
读一下学习群今天的消息，列出我还需要回复的内容。
按顺序下载这门课程的所有课时，并告诉我哪些被跳过了：<url>
```

### 手动配置

服务器通过 HTTP 提供 MCP，地址是 `http://127.0.0.1:47720/mcp`。在**设置 → AI 与智能体 → 连接到其他应用 → 更多选项**里创建一个连接，就能拿到令牌和适合你那款工具的现成配置片段。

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
<summary><b>Claude Desktop 和其他只支持 stdio 的客户端</b></summary>

`omniget-mcp` 随每个版本一起发布，负责把 stdio 桥接到正在运行的应用。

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
<summary><b>连接不上</b></summary>

- **`APP_NOT_RUNNING`**：打开 OmniGet，并在**设置 → AI 与智能体**里保持服务器开启。
- **`UNAUTHORIZED` 或 401**：令牌缺失或已被撤销。重新创建连接，粘贴新的配置片段。
- **缺少某个工具**：这个连接没有对应的权限。在**更多选项**里勾选。
- **端口被占用**：OmniGet 会依次尝试 47720 到 47729；设置页面会显示实际使用的端口。

</details>

---

## 你的智能体能做什么

<p align="center">
  <img src="assets/readme/loop-tools.webp" alt="Loop 打开红色工具箱，扳手、胶片、音符、放大镜、扫帚、相机和麦克风飞向一个终端" width="820" />
</p>

| | |
|---|---|
| **下载** | 把一个或二十个链接加入队列，列出格式，等待，暂停，重试，失败时读取诊断 |
| **整个网站和课程** | 操作内置浏览器，在 token 预算内读取页面，按顺序下载课程，为新网站编写连接器 |
| **文件和媒体** | 转换格式，读取已完成的文件，搜索你的书库 |
| **开发者工具** | 文件夹合成一个可直接用于提示词的文件，网页转成干净的 Markdown，整站抓取成文件，可轮换的代理池，HTTP 请求，端口，JSON，JWT，哈希，正则，FTP 和 SFTP |
| **聊天和动态** | 用你自己的会话，在已关联的聊天和社交动态里阅读和回复 |
| **智能体** | 列出工作区，启动并跟踪任务，查看 diff，查看待批准的请求，操作 Canvas |
| **记忆** | 查询并补充应用在不同会话之间记住的内容 |
| **你的电脑** | 扫描垃圾文件并制定清理计划；执行要等你点击 |

结果以结构化数据返回，过长的会按上限截断并存成文件，每个错误都会说明下一步该做什么。

---

## 控制权在你手里

<p align="center">
  <img src="assets/readme/loop-privacy.webp" alt="Loop 坐在合上的笔记本电脑上，手拿钥匙，身后是一面带挂锁的盾牌" width="820" />
</p>

- **只在本地。** 服务器监听 `127.0.0.1`，拒绝来自网页的请求。
- **每个工具一个令牌。** 每个连接都有自己的令牌，只拥有你勾选的权限。撤销其中一个，不影响其他连接。
- **点击的是你，不是智能体。** 新连接、清理以及写入你 Telegram 账号的任何操作，都在 OmniGet 窗口里等你确认。开启**先询问我**后，在你其他账号上发送消息和发布内容也要等你确认；该选项默认关闭。智能体永远不能批准自己的请求。
- **机密留在原地。** Cookie、令牌和密钥绝不会返回给智能体。
- **没有账号，也不收集**你下载了什么。OmniGet 只在这些情况下联网：访问你要的网站、检查更新、连接你配置的模型提供商。

---

## Canvas

<p align="center">
  <img src="assets/readme/loop-canvas.webp" alt="Loop 手握四根彩色连线，连线通向周围的四个终端窗口" width="820" />
</p>

一块面板，Claude Code、Codex、Gemini CLI、OpenCode 或本地模型在各自的终端里并排运行。拉一根连线，两个智能体就能对话。开启 **Lead 模式**，由一个智能体招募并协调其他智能体。每个账号的用量限额显示在屏幕边缘。

<p align="center">
  <img src="assets/readme/canvas.webp" alt="Canvas 上有一个修好了失败测试的智能体终端、另一个显示测试通过的终端和一张写着计划的便签，它们由连线相连" width="860" />
</p>

---

## 下载器

<p align="center">
  <img src="assets/readme/loop-downloader.webp" alt="一节链条断开，场记板、音符、照片和书飞向 Loop，被它接住" width="820" />
</p>

粘贴链接，选好画质，按回车。还没有链接？在同一个输入栏里输入几个词就能搜索视频。

<p align="center">
  <img src="assets/readme/link-card.webp" alt="粘贴链接后的主页：视频标题和时长、“下载视频”按钮，以及“自动”“仅音频”和“无声视频”三个选项" width="860" />
</p>

**画质及更多**里是其余选项：仅音频或无声视频、视频有多条音轨时的音频语言、保存文件夹、只下载视频的一段，或者设定稍后开始的时间。

<p align="center">
  <img src="assets/readme/downloads.webp" alt="“下载”页面，三个已完成的下载，每个都有“打开”和“在文件夹中显示”" width="860" />
</p>

| | |
|---|---|
| **视频和音频** | 为 YouTube、Instagram、TikTok、X、Reddit、Bilibili、Twitch、Vimeo 等网站自研了提取器，另外支持 [yt-dlp](https://github.com/yt-dlp/yt-dlp) 能处理的所有网站。最高 4K，播放器打不开新编码时可在设置里把视频格式选为**兼容性最佳**，也可以只要音频：M4A、MP3、Opus、FLAC、WAV |
| **图集** | 通过 [gallery-dl](https://github.com/mikf/gallery-dl) 下载整个图集和主页 |
| **文件** | 磁力链接和 `.torrent`，直链分块并行下载，HLS 流，直播录制 |
| **论文和模型** | arXiv 链接会保存 PDF，并在旁边生成公式保留为 LaTeX 的 Markdown，方便智能体直接阅读。还能下载 Hugging Face 的模型和数据集文件以及 GitHub Releases 附件，支持断点续传 |
| **Telegram** | 用你自己的账号下载消息、相册、指定范围和整个聊天 |
| **队列** | 断点续传，退避重试，按网站设置规则，关注频道，限速，代理池，重启后队列还在 |
| **浏览器扩展** | Chrome、Edge、Brave 和 Firefox：带着你的登录状态，把页面或其中的媒体发给 OmniGet |

yt-dlp、FFmpeg、aria2 和 gallery-dl 会自动安装和更新。不用装 Python，不用配 PATH，不用开终端。

只想用这一部分？**设置 → 外观 → 仅下载**会隐藏“工具”和 Canvas。

---

## 属于你的就留在你手里

<p align="center">
  <img src="assets/readme/loop-courses.webp" alt="Loop 抱着一摞带编号的课时、几本书和一份 PDF，走向一台屏幕上显示着文件夹的笔记本电脑" width="820" />
</p>

OmniGet 最初就是为了让大家保存自己付费购买的课程，现在依然如此。

- **你买过的课程。** 在内置浏览器里打开课程，用你自己的账号登录，勾选课时。它们会按顺序下载，连同字幕和文档。以后再运行一次，只会下载缺少的部分。
- **离线观看。** Video Player 会把文件夹变成一门课程：子文件夹成为章节，PDF 和代码跟随各自的课时，它还会记住你看到哪一课。
- **或者交给你的智能体。** 同一个下载器就是一组 MCP 工具，所以 `按顺序下载这门课程` 只是一句话。
- **你的文件，你的硬盘。** 所有内容都存进你选择的文件夹，用任何播放器都能打开。不需要账号，没有云端副本，也不用续费。
- **你自己的会话。** OmniGet 只打开你的登录本来就能打开的内容。带复制保护的课时会留在列表里，标记为 **Protected**，并被跳过。

详细步骤见 [Global Downloader 指南](https://getomniget.com/docs/global-downloader)。

---

## 工具

<p align="center">
  <img src="assets/readme/tools-hub.webp" alt="“工具”页面，卡片按媒体和下载分组" width="860" />
</p>

| | |
|---|---|
| **媒体** | Music · 视频播放器 · Tube Player · Read · 照片 |
| **下载** | 内置浏览器 · Telegram |
| **创作** | 格式转换 · PDF · 移除背景 · 录制 · Studio · 语音输入 |
| **设计** | 调色板 · 字体 · 图标 · Motion · 白板 · 组件 |
| **社交** | 手机聊天 · 服务器聊天 · 短帖 · 照片动态 · 短视频动态 · 论坛 · 图钉板 · 代码中心 · 调研 |
| **开发** | DevTools · 仓库转提示词 · Scrape · API |
| **系统** | 传输 · 系统清理 |

<p align="center">
  <img src="assets/readme/cleaner.webp" alt="“系统清理”按类别显示找到的垃圾文件" width="860" />
</p>

“系统清理”先扫描，再给出计划，只有你批准后才执行。文件会进入隔离区或废纸篓，在**历史记录**里可以撤销。

### 快捷工具

<p align="center">
  <img src="assets/readme/loop-quick-tools.webp" alt="Loop 倒挂在菜单栏上，撑开一个带六个圆形按钮的小面板" width="820" />
</p>

<p align="center">
  <img src="assets/readme/quick-tools.webp" alt="快捷工具面板：粘贴链接、录制、语音输入、调色板、端口和清理，保持唤醒，CPU、内存、磁盘和网络，占用最高的进程，以及输出音量" width="380" />
</p>

Loop 常驻菜单栏或系统托盘。点一下图标就会打开一个小面板：粘贴链接下载、保持电脑唤醒、剪贴板历史、常用文本片段、实时系统监视、音量，以及截屏录屏、听写、取色器、端口和清理的快捷入口。支持 Windows、macOS 和 Linux，每个系统只显示它能用的功能。面板关闭后，只有你开启的功能继续运行。

---

## 安装

<p align="center">
  <img src="assets/readme/loop-install.webp" alt="Loop 递出一个带绿色对勾的橙色包裹，身后是一台台式机、一台笔记本电脑和一台老式终端" width="820" />
</p>

**[从 getomniget.com 下载](https://getomniget.com/download)**。页面列出了每个文件的 SHA-256。更新在应用内推送。

| | |
|---|---|
| **Windows 10 和 11** | 安装版 `.exe`、便携版 `.exe`、`.msi` |
| **macOS 10.15+** | `.dmg`，支持 Apple Silicon 和 Intel |
| **Linux** | `.deb`、`.rpm`、`.AppImage`，支持 x86_64 |

在 macOS 上也可以用 Homebrew 安装：

```bash
brew tap tonhowtf/tap
brew install --cask omniget
```

在 Linux 上，一行命令会为你的系统选择 `.deb`、`.rpm` 或 AppImage，并在安装前核对 SHA-256：

```bash
curl -fsSL https://getomniget.com/install.sh | sh
```

在 Linux 上，一行命令会为你的系统选择 `.deb`、`.rpm` 或 AppImage，并在安装前核对 SHA-256：

```bash
curl -fsSL https://getomniget.com/install.sh | sh
```

<details>
<summary>首次启动的警告和杀毒软件</summary>

- **macOS：** 应用已用 Developer ID 签名并经 Apple 公证，所以和其他应用一样直接打开。1.0.2 之前的版本没有：如果 Gatekeeper 提示那个版本“已损坏”，请安装当前版本。
- **Windows：** 安装程序暂时还没有签名，所以 SmartScreen 会弹出一次蓝色提示框。点击**更多信息**，再点**仍要运行**。
- **Linux AppImage：** 遇到 libfuse 报错时，运行 `sudo apt install libfuse2`，或者改用 `.deb`。
- **杀毒软件：** 少数引擎会误报新的未签名 Windows 构建。先把文件的 SHA-256 和 `SHA256SUMS` 对比，再向厂商报告误报。不要关闭杀毒软件。

</details>

<details>
<summary>命令行</summary>

`omniget-cli` 和 `omniget-mcp` 随每个版本一起发布。加上 `--json` 可以得到机器可读的输出。

```bash
omniget-cli info <url>                        # 标题、格式和大小
omniget-cli download <url> -q 1080 -o ~/Videos
omniget-cli batch links.txt -m 3              # 每行一个 URL，同时下载 3 个
omniget-cli convert notes.md --to html
omniget-cli usage --watch 60                  # 每个账号的用量限额
```

[`claude-plugin/`](claude-plugin/omniget) 文件夹是一个 Claude Code 插件，可以根据链接下载并转写媒体，装不装桌面应用都能用。

</details>

<details>
<summary>从源码构建</summary>

需要 [Rust](https://rustup.rs/)（版本固定在 `rust-toolchain.toml`）、[Node.js](https://nodejs.org/)（见 `.nvmrc`）和 [pnpm](https://pnpm.io/)。

```bash
pnpm install
pnpm tauri dev
```

`pnpm tauri dev` 使用独立的配置档，不会动到已安装的 OmniGet。`pnpm dev:web` 不编译 Rust，直接在浏览器里打开界面。提交代码前请先读 [CONTRIBUTING.md](CONTRIBUTING.md)。

</details>

---

## 常见问题

<p align="center">
  <img src="assets/readme/loop-faq.webp" alt="Loop 在灯泡下读一本蓝色的书，周围的问号变成了对勾" width="820" />
</p>

### OmniGet 是什么？

一款免费、开源的桌面应用，支持 Windows、macOS 和 Linux。它的核心是一个本地 MCP 服务器，为你的编程智能体提供下载、媒体、文件、聊天和电脑管理等工具。它本身也是一个下载器：粘贴链接，拿到文件，或者为你买过的课程留一份离线副本。

### OmniGet 免费吗？

免费。它采用 GPL-3.0 许可，不需要账号，也不收集你下载内容的遥测数据。

### 使用 OmniGet 需要 AI 智能体吗？

不需要。在主页粘贴链接，文件就会下载下来，不用再设置别的。如果你只想用下载器，**设置 → 外观 → 仅下载**会隐藏“工具”和 Canvas。

### 需要 API 密钥或付费套餐吗？

不需要。下载、工具和 MCP 服务器都不需要密钥，也不需要订阅。你连接的智能体用的是它自己的账号，也就是你已经在 Claude Code、Codex 或 Cursor 里使用的那个。只有那些自己调用模型或付费服务的可选功能（比如摘要）才会要求密钥，提供商由你选择。

### 哪些 AI 智能体可以配合 OmniGet 使用？

Claude Code、Codex、Gemini CLI、Cursor 和 VS Code 通过 HTTP 连接 MCP 服务器。Claude Desktop 等只支持 stdio 的客户端使用随每个版本发布的 `omniget-mcp` 适配器。参见[一分钟完成连接](#一分钟完成连接)。

### ChatGPT、网页版 Claude 或 Grok 能用吗？

可以。在**设置 → AI 与智能体 → 连接到其他应用**里创建访问时选择**在云端**，然后把提示词粘贴给那个 AI。

### 智能体会不经我同意就在我的电脑上操作吗？

只能在你为该连接勾选的权限范围内操作。服务器只监听 `127.0.0.1`，每个连接都有自己的令牌。新连接、清理以及写入你 Telegram 账号的任何操作，始终要等你在 OmniGet 窗口中点击确认。在连接设置中开启**先询问我**后，在你其他账号上发送消息和发布内容也要等你确认；该选项默认关闭，如果你授予了这些权限，请将其打开。智能体永远不能批准自己的请求。参见[控制权在你手里](#控制权在你手里)。

### 我需要自己安装 yt-dlp、FFmpeg 或 Python 吗？

不需要。OmniGet 会自行安装并更新 yt-dlp、FFmpeg 和 gallery-dl，并在使用前校验每个工具的哈希值。

### OmniGet 可以从哪些网站下载？

YouTube、Instagram、TikTok、X、Reddit、Bilibili、Twitch 和 Vimeo 有专用提取器，yt-dlp 支持的所有网站也都可用。它还能通过 gallery-dl 下载图集，支持磁力链接、`.torrent` 文件和直链。

### 我的文件保存到哪里？

保存到**设置 → 下载 → 文件保存位置**里设定的文件夹。也可以让它每次下载都询问文件夹，或者按网站把文件分到各自的文件夹。

### 可以只要音频，或者只要视频的一段吗？

可以。粘贴链接后，**画质及更多**里有仅音频、无声视频、视频有多条音轨时的音频语言，以及用来只保留一段的开始和结束时间。

### OmniGet 能下载在线课程吗？

可以，前提是你自己的账号能打开。在内置浏览器里打开课程，登录并选择课时；带复制保护的课时会标记为 **Protected** 并被跳过。参见[属于你的就留在你手里](#属于你的就留在你手里)。

### OmniGet 会绕过 DRM 或付费墙吗？

不会。它只下载你自己的会话本来就能打开的内容。参见[合理使用](#合理使用)。

### 为什么 Windows 首次启动时会弹出警告？

Windows 安装程序暂时还没有签名，所以 SmartScreen 会询问一次。[安装](#安装)一节说明了该点哪里，[下载页面](https://getomniget.com/download)列出了每个文件的 SHA-256，方便你核对。macOS 版本已签名并经 Apple 公证，打开时没有警告。

### 如何更新？

更新在应用内推送。`.deb`、`.rpm`、Flatpak 和便携版不会自行更新，而是引导你前往下载页面。

### 哪个 OmniGet 是原版？

就是这个。参见[官方渠道](#官方渠道)。

### 我可以怎样帮忙？

阅读 [CONTRIBUTING.md](CONTRIBUTING.md) 和 [ARCHITECTURE.md](ARCHITECTURE.md)，挑一个 [good first issue](https://github.com/tonhowtf/omniget/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22)，或者在浏览器里[翻译界面](https://hosted.weblate.org/engage/omniget/)。

更多解答见[文档 FAQ](https://getomniget.com/docs/faq)。

---

## 官方渠道

OmniGet 只在以下地方发布，别处没有：

| | |
|---|---|
| **源代码和发布版本** | [github.com/tonhowtf/omniget](https://github.com/tonhowtf/omniget) |
| **官网和下载** | [getomniget.com](https://getomniget.com)，中文站：[getomniget.com/zh/](https://getomniget.com/zh/) |
| **Homebrew** | `tonhowtf/tap` |
| **社区** | [getomniget.com/community](https://getomniget.com/community) |
| **作者** | [@tonhowtf](https://github.com/tonhowtf) |

原版的应用标识符是 `wtf.tonho.omniget`，每个官方文件都与[下载页面](https://getomniget.com/download)上的 SHA-256 列表一致。

根据 GPL-3.0，分叉是合法的，也受欢迎。它们是独立的项目，有自己的构建和自己的更新，OmniGet 的作者无法修复它们，也无法为它们负责。使用 OmniGet 名称、却把你引向其他仓库的网站、商店页面或软件包，都不是我们的。这包括域名 `omniget.cn` 和地址 `OpenSelena/omniget`，后者现在打开的是一个名为 LibreGet 的分叉。[getomniget.com/zh/forks](https://getomniget.com/zh/forks) 说明了它们的区别。

## 合理使用

OmniGet 只下载你自己的会话本来就能打开的内容。它不绕过 DRM，不破解付费墙，也不共享账号凭据。它用于个人备份和你有权保存的内容；版权和各平台的条款由你自己负责。平台方请看 [PLATFORM-OWNERS.md](PLATFORM-OWNERS.md)。

## 参与贡献

[贡献指南](CONTRIBUTING.md) · [架构](ARCHITECTURE.md) · [治理](GOVERNANCE.md) · [获取帮助](SUPPORT.md) · [安全策略](SECURITY.md) · [行为准则](CODE_OF_CONDUCT.md)

[报告问题](https://getomniget.com/contact) · [翻译](https://hosted.weblate.org/engage/omniget/) · [社区](https://getomniget.com/community) · [更新日志](CHANGELOG.md) · [媒体资料包](MEDIA-KIT.md)

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/graphs/contributors"><img src="https://contrib.rocks/image?repo=tonhowtf/omniget&max=48" alt="为 OmniGet 做出贡献的人" /></a>
</p>

<p align="center">
  <a href="https://star-history.com/#tonhowtf/omniget&Date">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=tonhowtf/omniget&type=Date&theme=dark" />
      <img src="https://api.star-history.com/svg?repos=tonhowtf/omniget&type=Date" alt="OmniGet 的 GitHub 星标增长曲线" width="640" />
    </picture>
  </a>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/graphs/contributors"><img src="https://contrib.rocks/image?repo=tonhowtf/omniget&max=48" alt="为 OmniGet 做出贡献的人" /></a>
</p>

<p align="center">
  <a href="https://star-history.com/#tonhowtf/omniget&Date">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=tonhowtf/omniget&type=Date&theme=dark" />
      <img src="https://api.star-history.com/svg?repos=tonhowtf/omniget&type=Date" alt="OmniGet 的 GitHub 星标增长曲线" width="640" />
    </picture>
  </a>
</p>

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

- Authors and approvers: [Antonio Leandro](https://github.com/tonhowtf). Every release is approved by hand before it is signed.
- Reviewers: pull requests from contributors are reviewed by the author before they are merged.
- Signed binaries are built by GitHub Actions from this repository only.
- Privacy: see the [privacy policy](https://getomniget.com/privacy). OmniGet sends nothing to other systems unless you ask it to.

## 致谢

基于 [yt-dlp](https://github.com/yt-dlp/yt-dlp)、[FFmpeg](https://ffmpeg.org/)、[gallery-dl](https://github.com/mikf/gallery-dl)、[aria2](https://aria2.github.io/)、[librqbit](https://github.com/ikatson/rqbit)、[grammers](https://github.com/Lonami/grammers)、[whisper.cpp](https://github.com/ggml-org/whisper.cpp)、[Tauri](https://tauri.app) 和 [Svelte](https://svelte.dev) 构建。完整列表和许可证见 [THIRD_PARTY.md](THIRD_PARTY.md)。

Loop 是 OmniGet 的吉祥物。欢迎创作同人图；原始美术作品不得用于商业用途，也不得修改后再分发。

<p align="center">
  <a href="https://getomniget.com/download"><b>下载 OmniGet</b></a> · <a href="https://getomniget.com">getomniget.com</a> · <a href="LICENSE">GPL-3.0</a> · 作者：<a href="https://tonho.wtf/zh/projetos/omniget">Antonio Leandro</a>
</p>
