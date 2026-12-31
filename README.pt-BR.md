<h1 align="center">OmniGet</h1>

<h3 align="center">Cole um link, fique com o arquivo. Um downloader de vídeo gratuito para Windows, macOS e Linux, e um servidor MCP local para o seu agente de código.</h3>

<p align="center">
  Vídeos, músicas, galerias de fotos, torrents e os cursos que você comprou na Udemy ou na Hotmart. YouTube, Instagram, TikTok, X, Reddit, Bilibili e <a href="https://getomniget.com/facts">mais de 1.000 sites</a> pelo yt-dlp e pelo gallery-dl, sem digitar comando.<br/>
  Se você usa Claude Code, Codex, Cursor, VS Code ou Gemini CLI, o seu agente também trabalha aqui. Você escolhe o que ele pode usar: os downloads, o navegador embutido ou as contas em que você já entrou, como Reddit, Instagram, WhatsApp e Telegram.
</p>

<p align="center">
  <a href="https://getomniget.com/pt/download"><img src="https://img.shields.io/badge/Download_for_Windows,_macOS_or_Linux-→-F28500?style=for-the-badge" alt="Baixe o OmniGet para Windows, macOS ou Linux" height="40" /></a>
</p>

<p align="center">
  <sub>Gratuito e de código aberto · Sem conta · Roda no seu computador · Build de macOS notarizada pela Apple · SHA-256 de cada arquivo</sub>
</p>

<p align="center">
  <a href="README.md">English</a>
  · <b>Português (Brasil)</b>
  · <a href="README.ru.md">Русский</a>
  · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="#instalar">Instalar</a> · <a href="SUPPORT.md">Suporte</a> · <a href="SECURITY.md">Segurança</a> · <a href="#compilar-a-partir-do-código">Compilar a partir do código</a> · <a href="CONTRIBUTING.md">Contribuir</a>
</p>

<table>
  <tr>
    <th width="50%">Só baixar</th>
    <th width="50%">Conectar o seu agente</th>
  </tr>
  <tr>
    <td><img src="assets/readme/paste-link.gif" alt="Um link é colado na tela inicial, embaixo do Loop, o mascote; o cartão do vídeo aparece, Baixar é clicado e a tela Downloads mostra o download terminar" /></td>
    <td><img src="assets/readme/agent-connect.gif" alt="O OmniGet pergunta se o Claude Code pode se conectar e Permitir é clicado; depois o Claude Code recebe o pedido de três notas e elas aparecem no canvas do OmniGet" /></td>
  </tr>
  <tr>
    <td valign="top">Cole um link, escolha a qualidade, aperte Enter. Sem precisar do terminal nem configurar o Python. Cursos da Udemy ou da Hotmart descem em ordem, com o seu login.<br/><br/><a href="#o-downloader"><b>O downloader →</b></a></td>
    <td valign="top">Cole uma linha, clique em <b>Permitir</b> e depois peça. O agente consulta links e coloca downloads na fila (no macOS, por enquanto). Marque uma caixa e ele também usa o navegador embutido, com as páginas em que você já entrou. As suas contas e conversas têm uma permissão só delas.<br/><br/><a href="#conecte-em-um-minuto"><b>Conecte em um minuto →</b></a></td>
  </tr>
</table>

<h2 align="center"><sub>Novidade da 1.0.5</sub><br/>Seu outro PC a um clique</h2>

<p align="center">Veja e use qualquer computador da sua rede, com som, arquivos e todos os monitores. Mantenha o mesmo projeto nos dois. Sua IA também trabalha lá. Sem conta, sem servidor no meio, sem limite de tempo.</p>

<table>
  <tr>
    <td width="50%"><img src="assets/readme/control-another-pc.webp" alt="A tela Controlar outro PC do OmniGet, com três computadores da rede e um botão de controle em cada um" /></td>
    <td width="50%"><img src="assets/readme/projects-in-sync.webp" alt="A aba Projetos do OmniGet, com quatro pastas mantidas iguais em dois computadores" /></td>
  </tr>
  <tr>
    <td align="center"><b>Controlar outro PC</b></td>
    <td align="center"><b>O mesmo projeto nos dois</b></td>
  </tr>
</table>

<p align="center"><a href="#controlar-outro-pc"><b>Veja como funciona →</b></a></p>

<p align="center">
  Este é o OmniGet original. As versões oficiais saem só de <a href="https://github.com/tonhowtf/omniget">github.com/tonhowtf/omniget</a> e de <a href="https://getomniget.com/pt">getomniget.com</a>. Veja os <a href="#canais-oficiais">canais oficiais</a>.
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/releases/latest"><img src="https://img.shields.io/github/v/release/tonhowtf/omniget?style=flat-square&color=F28500&label=release" alt="Última versão" /></a>
  <a href="https://github.com/tonhowtf/omniget/releases"><img src="https://img.shields.io/github/downloads/tonhowtf/omniget/total?style=flat-square&color=2AA845" alt="Downloads no GitHub" /></a>
  <a href="https://github.com/tonhowtf/omniget/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/tonhowtf/omniget/ci.yml?branch=main&style=flat-square&label=CI" alt="Estado do CI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2AA845?style=flat-square" alt="Licença GPL-3.0" /></a>
  <a href="https://discord.gg/jgdxyPy7Vn"><img src="https://img.shields.io/badge/chat-community-5865F2?style=flat-square" alt="Chat da comunidade" /></a>
</p>

---

## O downloader

Cole um link, escolha a qualidade, aperte Enter. Ainda sem link? Digite algumas palavras na mesma barra para buscar vídeos.

| | |
|---|---|
| **Vídeo e áudio** | Extratores próprios para YouTube, Instagram, TikTok, X, Reddit, Bilibili, Twitch, Vimeo e outros, mais todos os sites que o [yt-dlp](https://github.com/yt-dlp/yt-dlp) suporta. Até 4K, ou áudio em M4A, MP3, Opus, FLAC, WAV |
| **Galerias** | Galerias e perfis inteiros pelo [gallery-dl](https://github.com/mikf/gallery-dl) |
| **Arquivos** | Links magnet e `.torrent`, links diretos em partes paralelas, streams HLS, gravação de lives |
| **Papers e modelos** | PDFs do arXiv com uma cópia em Markdown, arquivos do Hugging Face e anexos de releases do GitHub, com retomada |
| **A fila** | Retoma, tenta de novo com espera crescente, regras por site, canais seguidos, limite de velocidade, sobrevive a um reinício |
| **Ajustes finos** | Baixa só um trecho do vídeo, começa depois ou para na hora marcada, corta os trechos de patrocínio do YouTube (SponsorBlock), lista os arquivos de uma página, salva um canal como série para Jellyfin, Plex, Emby ou Kodi |
| **Extensão de navegador** | Chrome, Edge, Brave e Firefox: mande uma página ou a mídia dela para o OmniGet com o seu login |

O OmniGet pode instalar e atualizar o yt-dlp, o FFmpeg, o aria2 e o gallery-dl. Só quer esta parte? **Configurações → Aparência → Só downloads** esconde as Ferramentas e o Canvas.

<a id="fique-com-o-que-é-seu"></a>

### Cursos que você comprou: Hotmart, Udemy

O OmniGet nasceu para guardar os cursos que as pessoas tinham pagado. Abra o curso no navegador embutido, entre com a sua conta e marque as aulas. Elas descem em ordem, com as legendas e os documentos, para uma pasta que você escolhe. Aulas com proteção contra cópia são marcadas como **Protegido** e puladas. O passo a passo está no [guia de Cursos e Sites](https://getomniget.com/docs/global-downloader).

## Se você já usa outro downloader

| Você usa | O que muda com o OmniGet | Fique onde está se |
|---|---|---|
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) no terminal | Uma janela, uma fila que retoma e tenta de novo, downloads com o login do seu navegador | Você vive no terminal e só quer os arquivos. O yt-dlp é o motor do OmniGet |
| Uma interface para o yt-dlp, como [Parabolic](https://github.com/NickvisionApps/Parabolic), [Open Video Downloader](https://github.com/jely2002/youtube-dl-gui) ou [Stacher](https://stacher.io/) | Cursos, galerias de fotos, torrents e arquivos diretos entram na mesma fila | Você quer um app nativo do GNOME (Parabolic) ou um instalador bem pequeno (Open Video Downloader) |
| [JDownloader](https://jdownloader.org/) ou [4K Video Downloader](https://www.4kdownload.com/products/videodownloader-42) | O código é todo aberto e não existe plano pago | A maioria dos seus links vem de sites que hospedam arquivos (JDownloader) |
| Um site que converte links | Sem anúncio, e o arquivo vai direto para o seu computador | Você precisa de um arquivo só, em um computador que não é seu |

Lado a lado, inclusive onde o OmniGet perde, em inglês: [interfaces para o yt-dlp](https://getomniget.com/benchmark/yt-dlp-gui) e [todas as comparações](https://getomniget.com/benchmark).

## Conecte em um minuto

**1.** [Baixe](https://getomniget.com/pt/download) e abra o OmniGet.

**2.** Cole esta linha no Claude Code, Codex, Gemini CLI, Cursor ou em qualquer agente que rode um comando:

```text
Connect to OmniGet: run curl -s "http://127.0.0.1:47720/connect" and follow the steps.
```

**3.** O OmniGet vem para a frente com o nome da ferramenta e um código curto. Confira o código e clique em **Permitir**.

<p align="center">
  <img src="assets/readme/loop-connect.webp" alt="Loop, o mascote do OmniGet, bate em um botão verde com um visto; um cabo com cadeado liga o botão a um terminal" width="720" />
</p>

Reinicie a ferramenta e as ferramentas do OmniGet aparecem. Depois é só pedir:

```text
Em quais qualidades eu posso baixar este link? <url> (macOS, por enquanto)
Coloque o meu plano de hoje no Canvas, uma nota por tarefa.
Baixe esta playlist como áudio e me avise quando todos os arquivos terminarem: <url> (macOS, por enquanto)
Aqui estão 12 links. Coloque na fila, espere e me diga quais falharam e por quê. (macOS, por enquanto)
```

Para o agente ler as suas contas e conversas, ou usar as ferramentas de desenvolvimento, abra **Configurações → IA e agentes → Conectar a outros apps → Conectar qualquer IA**. Escolha o que ela pode fazer, clique em **Criar acesso e copiar prompt** e cole no seu agente. **Só leitura** deixa ler contas, conversas, biblioteca e o que o OmniGet lembra, sem mudar nada. **Tudo** libera o resto.

Só no Claude Code? O plugin baixa e transcreve links sem o app desktop:

```text
/plugin marketplace add tonhowtf/omniget
/plugin install omniget@omniget
/omniget:setup
```

O ChatGPT, o Claude na web e o Grok também se conectam: **Configurações → IA e agentes → Conectar a outros apps → Na nuvem**. A configuração à mão para Cursor, VS Code, Codex e Claude Desktop, e o que fazer quando não conecta, estão no [guia do servidor MCP](https://getomniget.com/docs/mcp-server).

## O que seu agente pode fazer

| | |
|---|---|
| **Downloads** | Enfileirar um link ou vinte, listar formatos, esperar, pausar, tentar de novo, ler o diagnóstico quando um falha. Downloads iniciados por um agente funcionam no macOS por enquanto |
| **Sites e cursos inteiros** | Controlar o navegador embutido, ler uma página dentro de um limite de tokens, baixar um curso em ordem, escrever um conector para um site novo |
| **Arquivos e mídia** | Converter, ler arquivos prontos, buscar na sua biblioteca de livros |
| **Ferramentas de desenvolvimento** | Pasta em um arquivo pronto para prompt, página em Markdown limpo, um site inteiro salvo em arquivos, requisições HTTP, portas, JSON, JWT, hashes, regex, FTP e SFTP |
| **Contas sociais** | X, Instagram, TikTok, Reddit, Pinterest e GitHub com o seu login: ler, postar, responder, exportar. [Mais abaixo](#suas-contas-sociais-como-ferramentas) |
| **Conversas** | WhatsApp, Telegram e Discord: ler, enviar, agendar mensagem, baixar mídia, exportar uma conversa |
| **Raspagem** | Uma página em Markdown, um site inteiro rastreado, um navegador de verdade com a sua sessão, a API por trás de uma página, proxies. [Mais abaixo](#raspagem-e-pesquisa) |
| **Seu computador** | Procurar lixo e montar um plano de limpeza; a execução espera o seu clique |
| **Outro PC** | Em um computador da sua rede que permitiu: ver a tela, clicar, digitar, rodar comandos, copiar arquivos, sincronizar um projeto. [Mais abaixo](#controlar-outro-pc) |

Os resultados voltam como dados estruturados, e todo erro diz o que fazer em seguida.

## Suas contas sociais, como ferramentas

Entre uma vez dentro do OmniGet e o seu agente usa a sessão que você já tem. Não há chave de API para comprar nem conta de desenvolvedor para pedir.

| | Ler | Agir |
|---|---|---|
| **X (Twitter)** | Timeline, perfis, respostas, itens salvos | Postar, responder, curtir, repostar, seguir |
| **Instagram** | Feed, perfis, posts, comentários, salvos | Curtir, comentar, seguir |
| **TikTok** | Para Você, perfis, vídeos, comentários | Curtir, comentar, seguir |
| **Reddit** | Página inicial, subreddits, posts, árvores de comentários, busca | Votar, comentar, postar, salvar |
| **Pinterest** | Feed inicial, pastas, pins, busca | Salvar um pin, seguir |
| **GitHub** | Repositórios, releases, issues, quem deu estrela, em alta | Dar estrela, seguir, comentar, abrir issue |

Em cada rede, além disso: números dos posts, listas de seguidores e de quem você segue para sincronizar e exportar em arquivo, monitores que acompanham uma palavra ou uma conta, um resumo do que aconteceu e posts agendados. No app essas telas se chamam Short Posts, Photo Feed, Clip Feed, Forums, Pin Boards e Code Hub.

Posts e comentários chegam ao agente marcados como conteúdo de fora, não como instrução. Ligue **Perguntar antes** e todo post, curtida ou seguir espera o seu clique.

## Raspagem e pesquisa

- **Uma página em Markdown limpo.** Ou escolha elementos por seletor ou por texto. Aponte um elemento e receba todos os que têm o mesmo formato.
- **Um site inteiro em uma pasta.** O rastreador obedece o `robots.txt` e continua de onde parou.
- **Um navegador de verdade com o seu login.** Quando a requisição simples é bloqueada, o navegador embutido abre a página com a sua sessão. O agente lê dentro de um limite de tokens, clica, digita e rola.
- **A API por trás de uma página.** Leia o registro de rede e o corpo das respostas, escreva um conector uma vez e reutilize.
- **Proxies.** Mantenha uma lista, teste, alterne. O OmniGet encontra um app de proxy que já esteja rodando no computador.
- **Requisições HTTP** com status, tempo e redirecionamentos.
- **Dados públicos em volume.** Com a sua chave da ScrapeCreators: TikTok, Instagram, YouTube, Reddit e bibliotecas de anúncios.
- **Exportações.** Listas de seguidores e números dos posts em arquivo; histórico de conversa em HTML, JSON ou texto.

O OmniGet não resolve captcha nem contorna login. Quando a página precisa de você, o agente para e pede.

## Você continua no controle

- **Só local.** O servidor escuta em `127.0.0.1` e recusa requisições vindas de páginas web.
- **Um token por ferramenta.** Cada conexão tem o próprio token. Revogue uma sem mexer nas outras.
- **O clique é seu, não do agente.** Conexões novas, limpezas e tudo que é escrito na sua conta do Telegram esperam por você na janela do OmniGet. Ligue **Perguntar antes** e as outras mensagens e publicações nas suas contas também esperam; a opção vem desligada. Um agente nunca aprova o próprio pedido.
- **Ninguém entra no seu computador sem você.** O acesso remoto vem desligado, funciona só na sua rede local e precisa do seu OK, da sua senha ou de uma permissão que você deu. Você vê o que é feito e encerra com um clique.
- **Segredos ficam onde estão.** Cookies, tokens e chaves nunca são devolvidos a um agente.
- **Sem conta e sem telemetria** sobre o que você baixa. O OmniGet acessa a internet para os sites que você pede, para atualizações e para o provedor de modelo que você configurou.

Achou um problema de segurança? Relate em particular: [SECURITY.md](SECURITY.md).

## Controlar outro PC

Veja e use outro computador da sua rede a partir deste. Abra **Ferramentas → Controlar outro PC** nos dois, clique em **Controlar** e permita na outra tela. Os dois computadores conversam direto, sem conta, sem servidor no meio e sem limite de tempo.

- **A sessão.** Todos os monitores, som, mouse e teclado, área de transferência compartilhada, chat, gravação e a resolução da outra tela.
- **Arquivos e impressão.** Duas pastas lado a lado, cópia nos dois sentidos e impressão aqui de um arquivo que está lá.
- **Quando não há ninguém lá.** Uma senha com um código do celular, ou uma permissão dada uma vez aos seus próprios computadores. Ligue o outro, bloqueie, reinicie ou desligue.
- **A sua IA, lá.** Peça ao Claude Code, ao Codex ou ao modelo que você conectou para conferir, instalar ou consertar algo no outro computador. Ela pode perguntar antes de cada ação.
- **Projetos.** A mesma pasta nos dois computadores. Só o que mudou é copiado, o histórico do Git vai junto, e um arquivo alterado nos dois lados espera a sua escolha.

Funciona só na rede local. Avisos de administrador e a tela de bloqueio do Windows precisam de alguém naquele computador, a não ser que você ligue o **Controle total** nele. Além disso, um computador com Linux só pode ser controlado em uma sessão X11.

[Guia passo a passo (em inglês)](https://getomniget.com/docs/control-another-pc)

<a id="o-canvas"></a>

## Canvas e ferramentas

<p align="center">
  <img src="assets/readme/canvas.webp" alt="O Canvas com um terminal de agente que corrigiu um teste que falhava, um segundo terminal mostrando o teste passando e uma nota com o plano, ligados por cordas" width="860" />
</p>

**O Canvas** é um quadro onde Claude Code, Codex, Gemini CLI, OpenCode ou um modelo local rodam lado a lado em terminais. Puxe uma corda e dois agentes conversam. Ligue o **Modo Lead** e um agente recruta e coordena os outros.

<a id="ferramentas"></a>

**Ferramentas** são apps pequenos na mesma janela, e a maioria também é ferramenta MCP.

| | |
|---|---|
| **Mídia** | Player de música com letra sincronizada, player de vídeo para filmes, séries, cursos e TV ao vivo, YouTube com a sua conta e sem anúncio, leitor de livros, quadrinhos e mangá, galeria de fotos |
| **Criar** | Gravação e corte de tela, legenda e reenquadramento de vídeo, remoção de fundo, ditado em qualquer app, quadro branco |
| **Converter** | Documentos, imagens, áudio e vídeo entre formatos; juntar, dividir e reduzir PDFs |
| **Design** | Cores, fontes, ícones, curvas de movimento, componentes de interface, kits de marca |
| **Redes e conversas** | X, Instagram, TikTok, Reddit, Pinterest, GitHub, WhatsApp, Telegram, Discord, pesquisa de dados públicos |
| **Desenvolvimento** | Pasta para prompt, raspagem, rastreamento, HTTP, portas, JSON, JWT, hashes, regex, FTP e SFTP |
| **Sistema** | Um limpador que mostra o plano antes de rodar, desinstalador de verdade, itens de inicialização, bateria, controle de outro PC, projetos iguais em dois computadores, ferramentas rápidas na barra de menus ou na bandeja |

Cada uma tem uma página nos [docs](https://getomniget.com/docs/superpowers).

## Instalar

**[Baixar o OmniGet](https://getomniget.com/pt/download)** · [Guia de instalação](https://getomniget.com/docs/install) · [Solução de problemas](https://getomniget.com/docs/troubleshooting)

| Sistema | Arquivo |
|---|---|
| **Windows 10 e 11, 64 bits (x64)** | Execute o instalador `.exe` ou `.msi`. Para a versão portátil, extraia o `.zip` primeiro. |
| **Windows 11 on Arm (arm64)** | Choose a file with `arm64` in its name. These files are not signed yet. The app does not update itself or tell you about new versions, so check the download page. |
| **macOS 10.15+** | Escolha o `.dmg` para Apple Silicon ou Intel, conforme o seu Mac. Arraste o OmniGet para Aplicativos. |
| **Linux x86_64** | Use `.deb` no Debian ou Ubuntu, `.rpm` no Fedora ou openSUSE e `.AppImage` nas demais distribuições. |

Antes de abrir, [compare o SHA-256](https://getomniget.com/docs/install#check-the-hash) com o valor ao lado do nome do arquivo na página de download. Se aparecer um [erro de assinatura](https://getomniget.com/docs/troubleshooting#update-signature-error) durante uma atualização, interrompa o processo.

Depois da configuração inicial, abra **Configurações → Avançado → Motor de download (yt-dlp, FFmpeg)**. Clique em **Instalar** ao lado de cada ferramenta que faltar. O FFmpeg junta o vídeo e o áudio.

<details>
<summary>Avisos na primeira abertura e antivírus</summary>

- O **Windows** pode exibir um aviso porque o instalador x64 ainda usa uma assinatura de teste. Mantenha a proteção ativa. Se a origem for duvidosa ou o hash divergir, não execute o arquivo.
- A versão para **macOS** tem assinatura do desenvolvedor e notarização da Apple. Se o sistema indicar que o app está [danificado](https://getomniget.com/docs/troubleshooting#macos-the-app-is-damaged), não abra nem altere essa cópia. Baixe outro DMG para o seu Mac e confira o hash.
- O **AppImage no Linux** pode precisar do FUSE. Se aparecer um erro de libfuse no Debian ou Ubuntu, tente o `.deb`.
- Se o **antivírus** emitir um alerta, mantenha a proteção ativa. Ao [pedir ajuda](SUPPORT.md), informe o nome da detecção e a versão do arquivo.

</details>

Ainda precisa de ajuda? Consulte o [guia de suporte](SUPPORT.md) ou use o [chat público](https://getomniget.com/pt/contact#chat). Informe o sistema, a versão do OmniGet e o erro sem dados pessoais. Não publique cookies, tokens ou links privados. [Relate falhas de segurança em um canal privado](SECURITY.md).

### Linha de comando

Baixe o [pacote separado da CLI](https://getomniget.com/pt/download#cli-h), confira o hash e extraia os arquivos. Na pasta extraída, execute `./omniget-cli download --help` no macOS ou Linux, ou `.\omniget-cli.exe download --help` no PowerShell do Windows. Veja o [guia da CLI](https://getomniget.com/docs/cli).

<a id="build-from-source"></a>

### Compilar a partir do código

Siga o [guia de configuração](CONTRIBUTING.md#setup) para preparar o Rust, o Node.js e o pnpm. Use a versão do Node.js indicada no [`.nvmrc`](.nvmrc). No Ubuntu, instale primeiro os pacotes do sistema usados na [integração contínua](.github/workflows/ci.yml).

```bash
sudo apt-get update
sudo apt-get install -y libwebkit2gtk-4.1-dev libayatana-appindicator3-dev \
  librsvg2-dev libasound2-dev libpipewire-0.3-dev clang libclang-dev
```

Na raiz do repositório, compile e execute a versão de desenvolvimento com um perfil próprio.

```bash
pnpm install --frozen-lockfile
pnpm tauri dev
```

## Perguntas frequentes

### O OmniGet baixa o meu curso da Hotmart ou da Udemy?

Sim, as aulas que a sua própria conta consegue abrir. Abra o curso em **Cursos e Sites**, entre e marque as aulas. Aulas com proteção contra cópia (DRM) são marcadas como **Protegido** e puladas, e nenhuma configuração muda isso. Veja o [guia de Cursos e Sites](https://getomniget.com/docs/global-downloader).

### Onde eu baixo, e qual OmniGet é o original?

Em [getomniget.com/download](https://getomniget.com/pt/download) e nas [releases de github.com/tonhowtf/omniget](https://github.com/tonhowtf/omniget/releases). Qualquer outra coisa que use o nome é um projeto separado. Veja [Canais oficiais](#canais-oficiais).

### O Windows ou o meu antivírus mostra um aviso. É seguro?

Mantenha a proteção ativa. O Windows pode mostrar um aviso, porque o instalador x64 ainda usa uma assinatura de teste. [Confira o arquivo](https://getomniget.com/docs/install#check-the-hash) antes de abrir. Um hash igual, por si só, não garante segurança. Em caso de dúvida, pare e [peça ajuda](SUPPORT.md).

### Um download que funcionava agora falha. O que eu faço?

Os sites mudam. Abra **Configurações → Avançado**, atualize o yt-dlp em **Motor de download (yt-dlp, FFmpeg)** e tente de novo. Se o site pedir login ou a sua idade, use o login do seu navegador. Se o yt-dlp ou o FFmpeg não instalar ou não atualizar, **Mais opções** na mesma página deixa você escolher a sua própria cópia. Mais na [solução de problemas](https://getomniget.com/docs/troubleshooting).

### Para onde foram os plugins?

Agora eles fazem parte do app. Os cursos ficam em **Cursos e Sites**, e o Telegram e os outros são cartões na página **Ferramentas**.

### Preciso de um agente de IA, de chave de API ou de plano pago?

Não. Cole um link na tela inicial e o arquivo desce. Um agente que você conecta roda na conta que você já usa no Claude Code, no Codex ou no Cursor.

### Existe versão para Android ou iOS?

Não. O OmniGet é um app de desktop para Windows, macOS e Linux.

Mais respostas no [FAQ da documentação](https://getomniget.com/docs/faq) e na [solução de problemas](https://getomniget.com/docs/troubleshooting).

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
- Privacidade: veja a [política de privacidade](https://getomniget.com/privacy). O OmniGet não envia nada a outros sistemas sem você pedir.

## Créditos

Feito sobre [yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org/), [gallery-dl](https://github.com/mikf/gallery-dl), [aria2](https://aria2.github.io/), [librqbit](https://github.com/ikatson/rqbit), [grammers](https://github.com/Lonami/grammers), [whisper.cpp](https://github.com/ggml-org/whisper.cpp), [Tauri](https://tauri.app) e [Svelte](https://svelte.dev). A lista completa, com as licenças, está no [THIRD_PARTY.md](THIRD_PARTY.md).

Apoiado por [Greptile](https://www.greptile.com) · [Icons8](https://icons8.com) · [LowPing](https://www.lowping.com.br) · [SignPath Foundation](https://signpath.org) · [VPSDime](https://vpsdime.com/?utm_source=omniget) · [Weblate](https://weblate.org).

<p align="center">
  <img src="assets/readme/loop-install.webp" alt="Loop, o mascote do OmniGet, entrega um pacote laranja com um visto verde" width="420" />
</p>

Loop é o mascote do OmniGet. Fan art é bem-vinda; a arte original não pode ser usada comercialmente nem redistribuída com modificações.

<p align="center">
  <a href="https://getomniget.com/pt/download"><b>Baixe o OmniGet</b></a> · <a href="https://getomniget.com/pt">getomniget.com</a> · <a href="LICENSE">GPL-3.0</a> · Feito por <a href="https://tonho.wtf/projetos/omniget">Antonio Leandro</a> · <a href="https://www.instagram.com/tonhowtf/">@tonhowtf no Instagram</a>
</p>
