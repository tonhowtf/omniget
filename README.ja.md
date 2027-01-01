<p align="center">
  <a href="https://getomniget.com"><img src="assets/readme/hero.webp" alt="OmniGet：リンクを貼れば、ファイルが手元に残る。マスコットのLoopが、アプリの画面の横でダウンロードをフォルダーに受け止めている" width="100%" /></a>
</p>

<p align="center">
  <b>Windows・macOS・Linux向けの、無料でオープンソースのダウンローダー。</b><br/>
  動画、音楽、ギャラリー、トレント、購入した講座を<a href="https://getomniget.com/facts">1,000以上のサイト</a>から保存できます。コーディングエージェントからも使えます。
</p>

<p align="center">
  <a href="https://getomniget.com/download"><img src="https://img.shields.io/badge/OmniGet%E3%82%92%E3%83%80%E3%82%A6%E3%83%B3%E3%83%AD%E3%83%BC%E3%83%89-F28500?style=for-the-badge" alt="OmniGetをダウンロード" height="38" /></a>
</p>

<p align="center">
  <sub>Windows · macOS · Linux &nbsp;|&nbsp; アカウント不要、広告なし、テレメトリーなし &nbsp;|&nbsp; GPL-3.0</sub>
</p>

<p align="center">
  <a href="README.md">English</a>
  · <a href="README.es.md">Español</a>
  · <b>日本語</b>
  · <a href="README.pt-BR.md">Português (Brasil)</a>
  · <a href="README.ru.md">Русский</a>
  · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <sub>スポンサー</sub><br/>
  <a href="https://www.swiftproxy.net/?ref=omniget"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/swiftproxy-dark.png" /><img src="assets/readme/swiftproxy.png" alt="Swiftproxy" height="48" /></picture></a><br/>
  <sub>Webスクレイピングとブラウザー自動化のためのレジデンシャルプロキシ。無料で試せて、コード<b>PROXY90</b>で10%割引。</sub>
</p>

<p align="center">
  <img src="assets/readme/download.webp" alt="アプリの録画：リンクを貼ると動画のカードが表示され、1080pを選ぶとダウンロードが完了する" width="100%" /><br/>
  <sub>Big Buck Bunnyを1080pで、リンクから完成したファイルまで。隅の数字は、録画を早送りしている部分を示します。</sub>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/releases/latest"><img src="https://img.shields.io/github/v/release/tonhowtf/omniget?style=flat-square&color=F28500&label=release" alt="最新リリース" /></a>
  <a href="https://github.com/tonhowtf/omniget/releases"><img src="https://img.shields.io/github/downloads/tonhowtf/omniget/total?style=flat-square&color=2AA845" alt="GitHubでのダウンロード数" /></a>
  <a href="https://github.com/tonhowtf/omniget/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/tonhowtf/omniget/ci.yml?branch=main&style=flat-square&label=CI" alt="CIの状態" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2AA845?style=flat-square" alt="ライセンス GPL-3.0" /></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/tonhowtf/omniget"><img src="https://api.scorecard.dev/projects/github.com/tonhowtf/omniget/badge?style=flat-square" alt="OpenSSF Scorecard" /></a>
  <a href="https://discord.gg/jgdxyPy7Vn"><img src="https://img.shields.io/badge/chat-community-5865F2?style=flat-square" alt="コミュニティチャット" /></a>
</p>

<a id="the-downloader"></a>

## リンクを貼る。ファイルが残る。

- **動画と音声**：YouTube、Reddit、Bilibili、Twitch、Vimeoなど、[yt-dlp](https://github.com/yt-dlp/yt-dlp)が対応するサイト。Instagram、TikTok、Xではログインが必要な場合があります。最大4K、音声だけならM4A、MP3、Opus、FLAC、WAV。
- **購入した講座**：HotmartとUdemyの講座を、順番どおりに字幕と資料付きで保存。コピー保護のあるレッスンは印を付けて飛ばします。
- **ギャラリー、トレント、ファイル**：gallery-dlによるプロフィール丸ごとの保存、マグネットリンク、直接リンクの分割並列ダウンロード、ライブ配信。
- **再起動しても消えないキュー**：再開、再試行、速度制限、サイトごとのルールに対応。

リンクがないときは、同じ入力欄に言葉を入れて検索できます。yt-dlp、JDownloader、4K Video Downloaderを使っていた方は、[OmniGetが負けている点も含めた比較](https://getomniget.com/benchmark)（英語）をご覧ください。

### 再生リストをまとめて

<p align="center">
  <img src="assets/readme/playlist.webp" alt="アプリの録画：再生リストのリンクを貼ると17本すべてが選ばれ、キューが最後まで進む" width="100%" /><br/>
  <sub>Blenderのオープンムービー17本を720pで、1つのリンクからダウンロード。</sub>
</p>

<a id="connect-in-one-minute"></a>

## エージェントもダウンロードできます

<p align="center">
  <img src="assets/readme/agent.webp" alt="録画：Claude Codeに3本の映画を頼むと、OmniGetのキューが3本ともダウンロードする" width="100%" /><br/>
  <sub>実際の動作です。ターミナルはClaude Codeのログから描き直したもので、OmniGetは画面の録画です。</sub>
</p>

OmniGetを開いた状態で、次の1行をClaude Code、Codex、Gemini CLI、Cursorなど、コマンドを実行できるエージェントに貼り付けます。

```text
Connect to OmniGet: run curl -s "http://127.0.0.1:47720/connect" and follow the steps.
```

OmniGetが前面に出て、ツール名と短いコードを表示します。**エージェントに表示されたコードと同じであることを確かめて**から、**許可**をクリックしてください。

<a id="you-stay-in-control"></a>

MCPサーバーはあなたのコンピューター上で動き、Webページからの要求を拒否します。ツールごとに専用のトークンが発行され、ダウンロード、内蔵ブラウザー、ログイン中のアカウントのうち何を使わせるかを選べます。**エージェントから始めるダウンロードは、現在macOSのみ対応です。**

<a id="what-your-agent-can-do"></a><a id="configure-it-by-hand"></a>

[エージェントにできることの一覧](https://getomniget.com/docs/mcp-server) · [手動で設定する](https://getomniget.com/docs/mcp-client) · [Claude Codeプラグイン](https://getomniget.com/docs/claude-plugin)

<a id="control-another-pc"></a>

## もう1台のPCも、ワンクリックで

<table>
  <tr>
    <td width="50%"><img src="assets/readme/control-another-pc.webp" alt="別のPCを操作する画面。ネットワーク上に3台のコンピューターが見つかっている" /></td>
    <td width="50%"><img src="assets/readme/projects-in-sync.webp" alt="プロジェクトのタブ。2台のコンピューターでフォルダーが同じ内容に保たれている" /></td>
  </tr>
</table>

同じネットワークにある別のコンピューターを、音声、ファイル、すべてのモニターも含めて表示・操作でき、同じプロジェクトを両方で保てます。2台は直接通信するので、アカウントも中継サーバーも時間制限もありません。Linuxのコンピューターを操作できるのはX11セッションのみです。[仕組み](https://getomniget.com/docs/control-another-pc)

<a id="the-canvas"></a>

## エージェントのためのボード

<p align="center">
  <img src="assets/readme/canvas.webp" alt="3つのエージェントのターミナルが並ぶCanvas。1つは失敗していたテストを直し、1つはその修正を確認して別のテストを求め、1つはメモを更新した" width="100%" />
</p>

Claude Code、Codex、Gemini CLI、OpenCode、ローカルモデルを並べて使えます。線でつなぐと、2つのエージェントが会話できます。

<a id="tools"></a>

[同じ画面で使える小さなツール](https://getomniget.com/docs/superpowers)もあります：変換、字幕、画面キャプチャー、PDF、音楽、リーダー、実行前に計画を見せるクリーナー。

## インストール

**[OmniGetをダウンロード](https://getomniget.com/download)** · [インストールガイド](https://getomniget.com/docs/install) · [トラブルシューティング](https://getomniget.com/docs/troubleshooting)

| システム | ファイル |
|---|---|
| **Windows 10・11、64ビット（x64）** | `.exe`または`.msi`のインストーラーを実行するか、ポータブル版の`.zip`を展開して使います。 |
| **Arm版Windows 11（arm64）** | 名前に`arm64`が入ったファイルを選びます。これらのファイルにはまだ署名がありません。アプリは自動更新も新バージョンの通知もしないため、ダウンロードページを確認してください。 |
| **macOS 10.15以降** | お使いのMacに合わせてApple Silicon用またはIntel用の`.dmg`を選び、OmniGetを「アプリケーション」へドラッグします。 |
| **Linux x86_64** | DebianとUbuntuは`.deb`、FedoraとopenSUSEは`.rpm`、その他のディストリビューションは`.AppImage`を選びます。 |

ファイルを開く前に、[SHA-256](https://getomniget.com/docs/install#check-the-hash)がダウンロードページのファイル名の横にある値と一致するか確認してください。更新時に[署名エラー](https://getomniget.com/docs/troubleshooting#update-signature-error)が出たら、更新を中止してください。

インストール後、**設定 → 詳細 → ダウンロードエンジン（yt-dlp、FFmpeg）**を開き、足りないツールの横にある**インストール**をクリックします。FFmpegは動画と音声を結合します。

<details>
<summary>初回起動時の警告とウイルス対策ソフト</summary>

- **Windows**では、まだ署名のないx64インストーラーに警告が出ることがあります。保護機能は有効のままにしてください。入手元がはっきりしない場合やハッシュが一致しない場合は、実行しないでください。
- **macOS**版はDeveloper IDで署名され、Appleの公証を受けています。[「壊れている」](https://getomniget.com/docs/troubleshooting#macos-the-app-is-damaged)と表示されたら、開いたり変更したりせず、お使いのMac用のDMGをダウンロードし直してハッシュを確認してください。
- **LinuxのAppImage**にはFUSEが必要な場合があります。DebianやUbuntuでlibfuseのエラーが出たら、`.deb`をお試しください。
- **ウイルス対策ソフト**の警告は確認が必要です。保護機能は有効のままにし、[サポートを求める](SUPPORT.md)ときは検出名とファイルのバージョンを添えてください。

</details>

解決しないときは、[サポートガイド](SUPPORT.md)を読むか、[公開チャット](https://getomniget.com/contact#chat)で質問してください。OS、OmniGetのバージョン、個人情報を除いたエラー文を添え、Cookie、トークン、非公開のリンクは載せないでください。[脆弱性は非公開で報告してください](SECURITY.md)。

[コマンドライン](https://getomniget.com/docs/cli) · [ソースからビルド](CONTRIBUTING.md#setup) · [よくある質問](https://getomniget.com/docs/faq)

## 公式チャンネル

OmniGetを公開しているのは次の場所だけです。

| | |
|---|---|
| **ソースコードとリリース** | [github.com/tonhowtf/omniget](https://github.com/tonhowtf/omniget) |
| **Webサイトとダウンロード** | [getomniget.com](https://getomniget.com) |
| **Homebrew** | `tonhowtf/tap` |
| **コミュニティ** | [getomniget.com/community](https://getomniget.com/community) |
| **作者** | Antonio Leandro： [GitHub](https://github.com/tonhowtf) · [Instagram](https://www.instagram.com/tonhowtf/) · [X](https://x.com/tonhowtf) |

本物のアプリケーション識別子は`wtf.tonho.omniget`です。公式ファイルはすべて、[ダウンロードページ](https://getomniget.com/download)のSHA-256一覧と一致します。

フォークはGPL-3.0のもとで合法であり歓迎しますが、別のプロジェクトです。OmniGetの名前を使いながら別のリポジトリへ誘導するWebサイト、ストアのページ、パッケージは、私たちのものではありません。ドメイン`omniget.cn`と、現在は別のプロジェクトが開くアドレス`OpenSelena/omniget`もこれに当たります。見分け方は[getomniget.com/forks](https://getomniget.com/forks)にあります。

## 適正な利用

OmniGetは、あなた自身のセッションですでに開けるものをダウンロードします。DRMの回避、有料の壁の突破、認証情報の共有は行いません。個人用のコピーと、保存する権利のあるコンテンツのためのものです。著作権と各プラットフォームの規約を守る責任は利用者にあります。プラットフォーム運営者の方は[PLATFORM-OWNERS.md](PLATFORM-OWNERS.md)をご覧ください。

## 貢献

[貢献ガイド](CONTRIBUTING.md) · [アーキテクチャー](ARCHITECTURE.md) · [ガバナンス](GOVERNANCE.md) · [ヘルプ](SUPPORT.md) · [セキュリティポリシー](SECURITY.md) · [行動規範](CODE_OF_CONDUCT.md) · [変更履歴](CHANGELOG.md) · [メディアキット](MEDIA-KIT.md)

画面の文章は、OmniGetを自由ソフトウェアとして無料でホストしている[Hosted Weblate](https://hosted.weblate.org/engage/omniget/)で、ボランティアが翻訳しています。言語を選べば、ブラウザー上で翻訳できます。

<p align="center">
  <a href="https://hosted.weblate.org/engage/omniget/"><img src="https://hosted.weblate.org/widget/omniget/frontend-json/svg-badge.svg" alt="Hosted Weblateでの翻訳状況" /></a>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/graphs/contributors"><img src="https://contrib.rocks/image?repo=tonhowtf/omniget&max=48" alt="OmniGetに貢献した人々" /></a>
</p>

## コード署名ポリシー

無料のコード署名は[SignPath.io](https://about.signpath.io/)、証明書は[SignPath Foundation](https://signpath.org/)が提供しています。

- 作者・承認者：[Antonio Leandro](https://github.com/tonhowtf)。どのリリースも、署名前に手作業で承認します。
- レビュー担当：貢献者のプルリクエストは、マージ前に作者が確認します。
- 署名付きバイナリーは、github.com/tonhowtf/omnigetからのみGitHub Actionsでビルドします。
- プライバシー：[プライバシーポリシー](https://getomniget.com/privacy)をご覧ください。OmniGetは起動時にアプリの更新を確認します。あなたが求めない限り、データをほかのシステムへ送ることはありません。

## クレジット

使用しているソフトウェア：[yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org/), [gallery-dl](https://github.com/mikf/gallery-dl), [aria2](https://aria2.github.io/), [librqbit](https://github.com/ikatson/rqbit), [grammers](https://github.com/Lonami/grammers), [whisper.cpp](https://github.com/ggml-org/whisper.cpp), [Tauri](https://tauri.app)、[Svelte](https://svelte.dev)。ライセンスを含む全一覧は[THIRD_PARTY.md](THIRD_PARTY.md)にあります。

支援：[Algolia DocSearch](https://docsearch.algolia.com) · [Codacy](https://www.codacy.com) · [Codecov](https://about.codecov.io) · [CodeRabbit](https://www.coderabbit.ai) · [DeepSource](https://deepsource.com) · [Greptile](https://www.greptile.com) · [Qodo](https://www.qodo.ai) · [SonarQube Cloud](https://www.sonarsource.com/products/sonarqube/cloud/) · [Sourcery](https://www.sourcery.ai) · [TestingBot](https://testingbot.com) · [VPSDime](https://vpsdime.com/?utm_source=omniget) · [Weblate](https://weblate.org).

[Simafri](https://www.simafri.com/en/managed-vps/) のホスティング：OmniGet のドキュメントとコミュニティサービスは、プロジェクトに提供された専用の安全なマネージド VPS で動いています。夜間バックアップ、システム更新、監視は Simafri が担当しています。

[InstallBuilder](https://installbuilder.com/) から無料ライセンスの提供を受けています。macOS で動作を確認済みですが、公式インストーラーは引き続き Tauri で作成しています。

一緒に使うと便利：[nekodrop](https://github.com/zheznanohana/nekodrop) を使うと、ダウンロードしたファイルを Windows PC から iPhone に送れます。[その他のプログラム](https://getomniget.com/docs/works-with)。

This project is tested with BrowserStack

申請済みのオープンソース支援プログラム： [Snyk](https://snyk.io) · [BugSnag](https://www.bugsnag.com).

<p align="center">
  <a href="https://www.bugsnag.com"><img src="assets/readme/bugsnag.svg" alt="BugSnag" height="40" /></a>
</p>

<p align="center">
  <img src="assets/readme/loop-install.webp" alt="OmniGetのマスコットLoopが、緑のチェックマークが付いたオレンジ色の荷物を手渡している" width="420" />
</p>

LoopはOmniGetのマスコットです。ファンアートは歓迎しますが、原画の商用利用と、改変しての再配布はできません。

<p align="center">
  <a href="https://getomniget.com/download"><b>OmniGetをダウンロード</b></a> · <a href="https://getomniget.com">getomniget.com</a> · <a href="LICENSE">GPL-3.0</a> · 制作：<a href="https://tonho.wtf/en/projetos/omniget">Antonio Leandro</a> · <a href="https://www.instagram.com/tonhowtf/">Instagramの@tonhowtf</a>
</p>
