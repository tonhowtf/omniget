<p align="center">
  <a href="https://getomniget.com/pt"><img src="assets/readme/hero.webp" alt="OmniGet: cole um link, fique com o arquivo. Loop, o mascote, segura um download em uma pasta ao lado da janela do app" width="100%" /></a>
</p>

<p align="center">
  <b>Um downloader gratuito e de código aberto para Windows, macOS e Linux.</b><br/>
  Vídeos, músicas, galerias, torrents e os cursos que você comprou, de <a href="https://getomniget.com/facts">mais de 1.000 sites</a>. O seu agente de código também pode usar.
</p>

<p align="center">
  <a href="https://getomniget.com/pt/download"><img src="https://img.shields.io/badge/Baixar_o_OmniGet-F28500?style=for-the-badge" alt="Baixar o OmniGet" height="38" /></a>
</p>

<p align="center">
  <sub>Windows · macOS · Linux &nbsp;|&nbsp; Sem conta, sem anúncio, sem telemetria &nbsp;|&nbsp; GPL-3.0</sub>
</p>

<p align="center">
  <a href="README.md">English</a>
  · <a href="README.es.md">Español</a>
  · <a href="README.ja.md">日本語</a>
  · <b>Português (Brasil)</b>
  · <a href="README.ru.md">Русский</a>
  · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <sub>PATROCÍNIO</sub><br/>
  <a href="https://www.swiftproxy.net/?ref=omniget"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/swiftproxy-dark.png" /><img src="assets/readme/swiftproxy.png" alt="Swiftproxy" height="48" /></picture></a><br/>
  <sub>Proxies residenciais para coleta de dados na web e automação de navegador. Teste grátis e 10% de desconto com o código <b>PROXY90</b>.</sub>
</p>

<p align="center">
  <img src="assets/readme/download.webp" alt="Gravação do app: um link é colado, o cartão do vídeo aparece, 1080p é escolhido e o download termina" width="100%" /><br/>
  <sub>Big Buck Bunny em 1080p, do link ao arquivo pronto. O número aparece no canto quando a gravação acelera.</sub>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/releases/latest"><img src="https://img.shields.io/github/v/release/tonhowtf/omniget?style=flat-square&color=F28500&label=release" alt="Latest release" /></a>
  <a href="https://github.com/tonhowtf/omniget/releases"><img src="https://img.shields.io/github/downloads/tonhowtf/omniget/total?style=flat-square&color=2AA845" alt="GitHub Downloads" /></a>
  <a href="https://github.com/tonhowtf/omniget/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/tonhowtf/omniget/ci.yml?branch=main&style=flat-square&label=CI" alt="CI status" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2AA845?style=flat-square" alt="License GPL-3.0" /></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/tonhowtf/omniget"><img src="https://api.scorecard.dev/projects/github.com/tonhowtf/omniget/badge?style=flat-square" alt="OpenSSF Scorecard" /></a>
  <a href="https://discord.gg/jgdxyPy7Vn"><img src="https://img.shields.io/badge/chat-community-5865F2?style=flat-square" alt="Community chat" /></a>
</p>

<a id="o-downloader"></a>

## Cole um link. Fique com o arquivo.

- **Vídeo e áudio** do YouTube, Instagram, TikTok, X, Reddit, Bilibili, Twitch, Vimeo e de todos os sites que o [yt-dlp](https://github.com/yt-dlp/yt-dlp) suporta. Até 4K, ou só o áudio em M4A, MP3, Opus, FLAC e WAV.
- **Cursos que você comprou** na Hotmart ou na Udemy, em ordem, com legendas e documentos. Aulas com proteção contra cópia são marcadas e puladas.
- **Galerias, torrents e arquivos.** Perfis inteiros pelo gallery-dl, links magnet, links diretos em partes paralelas e lives.
- **Uma fila que sobrevive a um reinício**, com retomada, nova tentativa, limite de velocidade e regras por site.

Sem link? Digite algumas palavras na mesma barra e busque. Vem do yt-dlp, do JDownloader ou do 4K Video Downloader? [Veja as comparações, inclusive onde o OmniGet perde](https://getomniget.com/benchmark) (em inglês).

### Uma playlist inteira de uma vez

<p align="center">
  <img src="assets/readme/playlist.webp" alt="Gravação do app: o link de uma playlist é colado, os 17 filmes aparecem marcados, a fila começa e tudo termina" width="100%" /><br/>
  <sub>17 filmes livres da Blender em 720p, baixados com um link só.</sub>
</p>

<a id="conecte-em-um-minuto"></a>

## O seu agente também baixa

<p align="center">
  <img src="assets/readme/agent.webp" alt="Gravação: o Claude Code recebe o pedido de três filmes e a fila do OmniGet baixa os três" width="100%" /><br/>
  <sub>Execução real. O terminal foi redesenhado a partir do registro do próprio Claude Code; o OmniGet é gravação de tela.</sub>
</p>

Com o OmniGet aberto, cole esta linha no Claude Code, Codex, Gemini CLI, Cursor ou em qualquer agente que rode comandos:

```text
Connect to OmniGet: run curl -s "http://127.0.0.1:47720/connect" and follow the steps.
```

O OmniGet vem para a frente com o nome da ferramenta e um código curto. **Confira se é o mesmo código que o seu agente mostra** e clique em **Permitir**.

O servidor MCP roda no seu computador e recusa requisições vindas de páginas web. Cada ferramenta recebe o próprio token, e você escolhe o que ela pode usar: os downloads, o navegador embutido ou as contas em que você já entrou. **Downloads iniciados por um agente funcionam no macOS por enquanto.**

[Tudo o que o seu agente pode fazer](https://getomniget.com/docs/mcp-server) · [Configurar à mão](https://getomniget.com/docs/mcp-client) · [Plugin do Claude Code](https://getomniget.com/docs/claude-plugin)

<a id="controlar-outro-pc"></a>

## Seu outro PC a um clique

<table>
  <tr>
    <td width="50%"><img src="assets/readme/control-another-pc.webp" alt="A tela Controlar outro PC, com três computadores encontrados na rede" /></td>
    <td width="50%"><img src="assets/readme/projects-in-sync.webp" alt="A aba Projetos, com pastas mantidas iguais em dois computadores" /></td>
  </tr>
</table>

Veja e use outro computador da sua rede, com som, arquivos e todos os monitores, e mantenha o mesmo projeto nos dois. Eles conversam direto: sem conta, sem servidor no meio, sem limite de tempo. Um computador com Linux só pode ser controlado em uma sessão X11. [Como funciona](https://getomniget.com/docs/control-another-pc)

<a id="o-canvas"></a>

## Um quadro para os seus agentes

<p align="center">
  <img src="assets/readme/canvas.webp" alt="O Canvas com três terminais de agentes: um corrigiu um teste que falhava, outro revisou a correção e pediu mais um teste, e o terceiro atualizou as notas" width="100%" />
</p>

Claude Code, Codex, Gemini CLI, OpenCode ou um modelo local lado a lado. Puxe uma corda e dois agentes conversam.

<a id="ferramentas"></a>

Há também [ferramentas pequenas na mesma janela](https://getomniget.com/docs/superpowers): conversor, legendas, captura de tela, PDF, música, leitor e um limpador que mostra o plano antes de rodar.

## Instalar

**[Baixar o OmniGet](https://getomniget.com/pt/download)** · [Guia de instalação](https://getomniget.com/docs/install) · [Solução de problemas](https://getomniget.com/docs/troubleshooting)

| Sistema | Arquivo |
|---|---|
| **Windows 10 e 11, 64 bits (x64)** | Execute o instalador `.exe` ou `.msi`. Para a versão portátil, extraia o `.zip` primeiro. |
| **Windows 11 em Arm (arm64)** | Escolha um arquivo com `arm64` no nome. Esses arquivos ainda não são assinados. O app não se atualiza sozinho nem avisa de versões novas, então confira a página de download. |
| **macOS 10.15+** | Escolha o `.dmg` para Apple Silicon ou Intel, conforme o seu Mac. Arraste o OmniGet para Aplicativos. |
| **Linux x86_64** | Use `.deb` no Debian ou Ubuntu, `.rpm` no Fedora ou openSUSE e `.AppImage` nas demais distribuições. |

Antes de abrir, [compare o SHA-256](https://getomniget.com/docs/install#check-the-hash) com o valor ao lado do nome do arquivo na página de download. Se aparecer um [erro de assinatura](https://getomniget.com/docs/troubleshooting#update-signature-error) durante uma atualização, interrompa o processo.

Depois da configuração inicial, abra **Configurações → Avançado → Motor de download (yt-dlp, FFmpeg)**. Clique em **Instalar** ao lado de cada ferramenta que faltar. O FFmpeg junta o vídeo e o áudio.

<details>
<summary>Avisos na primeira abertura e antivírus</summary>

- O **Windows** pode exibir um aviso porque o instalador x64 ainda não é assinado. Mantenha a proteção ativa. Se a origem for duvidosa ou o hash divergir, não execute o arquivo.
- A versão para **macOS** tem assinatura do desenvolvedor e notarização da Apple. Se o sistema indicar que o app está [danificado](https://getomniget.com/docs/troubleshooting#macos-the-app-is-damaged), não abra nem altere essa cópia. Baixe outro DMG para o seu Mac e confira o hash.
- O **AppImage no Linux** pode precisar do FUSE. Se aparecer um erro de libfuse no Debian ou Ubuntu, tente o `.deb`.
- Se o **antivírus** emitir um alerta, mantenha a proteção ativa. Ao [pedir ajuda](SUPPORT.md), informe o nome da detecção e a versão do arquivo.

</details>

Ainda precisa de ajuda? Consulte o [guia de suporte](SUPPORT.md) ou use o [chat público](https://getomniget.com/pt/contact#chat). Informe o sistema, a versão do OmniGet e o erro sem dados pessoais. Não publique cookies, tokens ou links privados. [Relate falhas de segurança em um canal privado](SECURITY.md).

[Linha de comando](https://getomniget.com/docs/cli) · [Compilar a partir do código](CONTRIBUTING.md#setup) · [Perguntas frequentes](https://getomniget.com/docs/faq)

## Canais oficiais

O OmniGet é publicado nestes lugares e em nenhum outro:

| | |
|---|---|
| **Código-fonte e releases** | [github.com/tonhowtf/omniget](https://github.com/tonhowtf/omniget) |
| **Site e downloads** | [getomniget.com](https://getomniget.com) |
| **Homebrew** | `tonhowtf/tap` |
| **Comunidade** | [getomniget.com/community](https://getomniget.com/community) |
| **Autor** | Antonio Leandro: [GitHub](https://github.com/tonhowtf) · [Instagram](https://www.instagram.com/tonhowtf/) · [X](https://x.com/tonhowtf) |

O identificador de aplicativo do original é `wtf.tonho.omniget`, e todo arquivo oficial bate com a lista de SHA-256 da [página de download](https://getomniget.com/pt/download).

Forks são legais pela GPL-3.0 e bem-vindos, mas são projetos separados. Um site, uma página de loja ou um pacote que usa o nome OmniGet e manda você para outro repositório não é nosso. Isso inclui o domínio `omniget.cn` e o endereço `OpenSelena/omniget`, que hoje abre outro projeto. [getomniget.com/forks](https://getomniget.com/forks) separa um do outro.

## Uso justo

O OmniGet baixa o que a sua própria sessão já consegue abrir. Ele não quebra DRM, não fura paywall e não compartilha credenciais. Serve para cópias pessoais e conteúdo que você tem o direito de guardar; os direitos autorais e os termos de cada plataforma são responsabilidade sua. Donos de plataforma: veja o [PLATFORM-OWNERS.md](PLATFORM-OWNERS.md).

## Contribuir

[Guia de contribuição](CONTRIBUTING.md) · [Arquitetura](ARCHITECTURE.md) · [Governança](GOVERNANCE.md) · [Obter ajuda](SUPPORT.md) · [Política de segurança](SECURITY.md) · [Código de conduta](CODE_OF_CONDUCT.md) · [Changelog](CHANGELOG.md) · [Kit de mídia](MEDIA-KIT.md)

A interface é traduzida por voluntários no [Hosted Weblate](https://hosted.weblate.org/engage/omniget/), que hospeda o OmniGet de graça como projeto livre. Escolha o seu idioma lá e traduza pelo navegador.

<p align="center">
  <a href="https://hosted.weblate.org/engage/omniget/"><img src="https://hosted.weblate.org/widget/omniget/frontend-json/svg-badge.svg" alt="Estado da tradução no Hosted Weblate" /></a>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/graphs/contributors"><img src="https://contrib.rocks/image?repo=tonhowtf/omniget&max=48" alt="Pessoas que contribuíram com o OmniGet" /></a>
</p>

## Política de assinatura de código

Assinatura de código gratuita fornecida pela [SignPath.io](https://about.signpath.io/), certificado da [SignPath Foundation](https://signpath.org/).

- Autor e aprovador: [Antonio Leandro](https://github.com/tonhowtf). Cada versão é aprovada à mão antes de ser assinada.
- Revisão: os pull requests de colaboradores são revisados pelo autor antes do merge.
- Os binários assinados são compilados pelo GitHub Actions, só a partir de github.com/tonhowtf/omniget.
- Privacidade: veja a [política de privacidade](https://getomniget.com/privacy). O OmniGet procura atualizações do app ao abrir. Ele não envia dados seus a outros sistemas sem você pedir.

## Créditos

Feito sobre [yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org/), [gallery-dl](https://github.com/mikf/gallery-dl), [aria2](https://aria2.github.io/), [librqbit](https://github.com/ikatson/rqbit), [grammers](https://github.com/Lonami/grammers), [whisper.cpp](https://github.com/ggml-org/whisper.cpp), [Tauri](https://tauri.app) e [Svelte](https://svelte.dev). A lista completa, com as licenças, está no [THIRD_PARTY.md](THIRD_PARTY.md).

Apoiado por [Algolia DocSearch](https://docsearch.algolia.com) · [Codacy](https://www.codacy.com) · [Codecov](https://about.codecov.io) · [CodeRabbit](https://www.coderabbit.ai) · [DeepSource](https://deepsource.com) · [Greptile](https://www.greptile.com) · [Qodo](https://www.qodo.ai) · [SonarQube Cloud](https://www.sonarsource.com/products/sonarqube/cloud/) · [Sourcery](https://www.sourcery.ai) · [TestingBot](https://testingbot.com) · [VPSDime](https://vpsdime.com/?utm_source=omniget) · [Weblate](https://weblate.org).

Hospedado pela [Simafri](https://www.simafri.com/en/managed-vps/): a documentação e os serviços da comunidade do OmniGet têm um VPS gerenciado e protegido só para eles, oferecido ao projeto. A Simafri cuida dos backups noturnos, das atualizações do sistema e do monitoramento.

O [InstallBuilder](https://installbuilder.com/) deu uma licença gratuita ao projeto. Já testamos no macOS; os instaladores oficiais continuam sendo feitos com o Tauri.

Combina com o [nekodrop](https://github.com/zheznanohana/nekodrop): envie um download pronto do PC com Windows para o iPhone. [Mais programas](https://getomniget.com/docs/works-with).

<p align="center">
  <img src="assets/readme/loop-install.webp" alt="Loop, o mascote do OmniGet, entrega um pacote laranja com um visto verde" width="420" />
</p>

Loop é o mascote do OmniGet. Fan art é bem-vinda; a arte original não pode ser usada comercialmente nem redistribuída com modificações.

<p align="center">
  <a href="https://getomniget.com/pt/download"><b>Baixe o OmniGet</b></a> · <a href="https://getomniget.com/pt">getomniget.com</a> · <a href="LICENSE">GPL-3.0</a> · Feito por <a href="https://tonho.wtf/projetos/omniget">Antonio Leandro</a> · <a href="https://www.instagram.com/tonhowtf/">@tonhowtf no Instagram</a>
</p>
