<h1 align="center">OmniGet</h1>

<p align="center">
  <a href="README.md">English</a>
  · <b>Português (Brasil)</b>
  · <a href="README.ru.md">Русский</a>
  · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="https://getomniget.com"><img src="assets/readme/loop-mcp-hero.gif" alt="Loop, o mascote do OmniGet, voa montado em um plugue laranja enquanto os cabos chegam a três janelas de terminal" width="820" /></a>
</p>

<h3 align="center">Um servidor MCP local para o seu agente de código. Um downloader para qualquer link. Um app só, gratuito.</h3>

<p align="center">
  Conecte o Claude Code, o Codex, o Cursor, o VS Code ou o Gemini CLI e o seu agente trabalha no seu computador, com as suas contas já logadas.<br/>
  Também é um downloader por conta própria: cole um link e fique com o vídeo, a música, o torrent ou o curso que você comprou.
</p>

<p align="center">
  <a href="https://getomniget.com/download"><img src="https://img.shields.io/badge/Download_for_Windows,_macOS_or_Linux-→-F28500?style=for-the-badge" alt="Baixe o OmniGet para Windows, macOS ou Linux" height="40" /></a>
</p>

<p align="center">
  <sub>Gratuito e de código aberto · Sem conta · Roda no seu computador · Build de macOS notarizada pela Apple · SHA-256 de cada arquivo</sub>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/releases/latest"><img src="https://img.shields.io/github/v/release/tonhowtf/omniget?style=flat-square&color=F28500&label=release" alt="Última versão" /></a>
  <a href="https://github.com/tonhowtf/omniget/stargazers"><img src="https://img.shields.io/github/stars/tonhowtf/omniget?style=flat-square&color=F28500" alt="Estrelas no GitHub" /></a>
  <a href="https://github.com/tonhowtf/omniget/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/tonhowtf/omniget/ci.yml?branch=main&style=flat-square&label=CI" alt="Estado do CI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2AA845?style=flat-square" alt="Licença GPL-3.0" /></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/tonhowtf/omniget"><img src="https://api.scorecard.dev/projects/github.com/tonhowtf/omniget/badge?style=flat-square" alt="OpenSSF Scorecard" /></a>
  <a href="https://hosted.weblate.org/engage/omniget/"><img src="https://hosted.weblate.org/widget/omniget/frontend-json/svg-badge.svg" alt="Estado da tradução" /></a>
  <a href="https://glama.ai/mcp/servers/tonhowtf/omniget"><img src="https://glama.ai/mcp/servers/tonhowtf/omniget/badges/score.svg" alt="Servidor MCP do OmniGet no Glama" height="20" /></a>
  <a href="https://discord.gg/jgdxyPy7Vn"><img src="https://img.shields.io/badge/chat-community-5865F2?style=flat-square" alt="Chat da comunidade" /></a>
</p>

<p align="center">
  Apoiado por <a href="https://www.coderabbit.ai">CodeRabbit</a> · <a href="https://www.greptile.com">Greptile</a> · <a href="https://icons8.com">Icons8</a> · <a href="https://www.lowping.com.br">LowPing</a> · <a href="https://signpath.org">SignPath</a> · <a href="https://squarecloud.app">Square Cloud</a>
</p>

<p align="center">
  Este é o OmniGet original. As versões oficiais saem só deste repositório e de <a href="https://getomniget.com">getomniget.com</a>. Veja os <a href="#canais-oficiais">canais oficiais</a>.
</p>

<p align="center">
  <a href="#conecte-em-um-minuto">Conectar um agente</a> · <a href="#o-que-seu-agente-pode-fazer">Ferramentas do agente</a> · <a href="#você-continua-no-controle">Segurança</a> · <a href="#o-canvas">Canvas</a> · <a href="#o-downloader">Downloader</a> · <a href="#fique-com-o-que-é-seu">Cursos</a> · <a href="#ferramentas">Ferramentas</a> · <a href="#instalar">Instalar</a> · <a href="#perguntas-frequentes">FAQ</a> · <a href="#canais-oficiais">Canais oficiais</a>
</p>

https://github.com/user-attachments/assets/35f10eaa-8035-4844-9a1d-efb097be1f9a

---

- **Um servidor MCP local em vez de dez.** Conecte Claude Code, Codex, Cursor, VS Code ou Gemini CLI com uma linha colada e um clique.
- **Suas próprias sessões, nunca na nuvem.** Tudo roda localmente em `127.0.0.1` num app leve em Rust/Tauri — seus cookies, tokens e arquivos ficam no seu disco.
- **Você continua no controle.** Um token por ferramenta, permissões por escopo e aprovação explícita na janela do OmniGet antes de ações destrutivas.
- **Um downloader nativo completo embutido.** Cole qualquer link ou use a extensão do navegador para vídeo, áudio, galerias, torrents e cursos que você comprou — ative **Somente downloads** quando quiser só o downloader.

---

## Dois jeitos de usar

<table>
  <tr>
    <th width="50%">Conectar o seu agente</th>
    <th width="50%">Só baixar</th>
  </tr>
  <tr>
    <td><img src="assets/readme/agent-download.gif" alt="Um agente pede ao OmniGet dois filmes do Internet Archive; a tela de Downloads mostra cada um indo da fila até concluído" /></td>
    <td><img src="assets/readme/paste-link.gif" alt="Um link é colado na tela inicial, o cartão do vídeo aparece, Baixar vídeo é clicado e a tela Downloads mostra o download terminar" /></td>
  </tr>
  <tr>
    <td valign="top">Uma linha colada conecta o Claude Code, o Codex, o Cursor, o VS Code ou o Gemini CLI. O agente baixa, transcreve, lê páginas logadas e as suas conversas. Conexões novas e limpezas esperam o seu clique na janela do OmniGet.<br/><br/><a href="#conecte-em-um-minuto"><b>Conecte em um minuto →</b></a></td>
    <td valign="top">Cole um link, escolha a qualidade, aperte Enter. Vídeo, áudio, galerias, torrents e os cursos que você comprou. Sem terminal, sem Python, nada mais para instalar.<br/><br/><a href="#o-downloader"><b>O downloader →</b></a></td>
  </tr>
</table>

O app inteiro em 84 segundos:

https://github.com/user-attachments/assets/35f10eaa-8035-4844-9a1d-efb097be1f9a

---

## Conecte em um minuto

<p align="center">
  <img src="assets/readme/loop-connect.webp" alt="Loop bate em um botão verde com um visto; um cabo com cadeado liga o botão a um terminal" width="820" />
</p>

**1.** Abra o OmniGet.

**2.** Cole esta linha no Claude Code, Codex, Gemini CLI, Cursor ou em qualquer agente que rode um comando:

```text
Conecte ao OmniGet: rode curl -s "http://127.0.0.1:47720/connect" e siga os passos.
```

**3.** O OmniGet vem para a frente com o nome da ferramenta e um código curto. Confira o código e clique em **Permitir**.

O OmniGet grava o servidor dele e um token privado na configuração da própria ferramenta. Reinicie a ferramenta e as ferramentas do OmniGet aparecem. Prefere botões? **Configurações → IA e agentes → Conectar a outros apps** faz o mesmo: dê um nome à IA, escolha o que ela pode fazer e copie o prompt. O mesmo formulário conecta uma IA que roda na nuvem, como o ChatGPT, o Claude na web ou o Grok: escolha **Na nuvem**.

<p align="center">
  <img src="assets/readme/mcp-connect.webp" alt="A seção Conectar a outros apps nas Configurações: um nome para a IA, Neste computador ou Na nuvem, o que ela pode fazer e um botão que cria o acesso e copia o prompt" width="860" />
</p>

Só no Claude Code? O plugin entra com três comandos e baixa e transcreve links sem o app desktop. O último instala o yt-dlp e o FFmpeg se faltarem:

```text
/plugin marketplace add tonhowtf/omniget
/plugin install omniget@omniget
/omniget:setup
```

Depois é só pedir:

```text
Baixe esta playlist como áudio e me avise quando todos os arquivos terminarem: <url>
Aqui estão 12 links. Coloque na fila, espere e me diga quais falharam e por quê.
Transforme esta pasta em um arquivo só que eu possa colar em um prompt, com menos de 50 mil tokens.
O que está usando a porta 3000? Pare.
Leia as mensagens de hoje no grupo de estudos e liste o que ainda preciso responder.
Baixe todas as aulas deste curso em ordem e me diga quais foram puladas: <url>
```

### Configure à mão

O servidor fala MCP por HTTP em `http://127.0.0.1:47720/mcp`. Crie uma conexão em **Configurações → IA e agentes → Conectar a outros apps → Mais opções** para receber um token e um trecho pronto para a sua ferramenta.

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
<summary><b>Claude Desktop e outros clientes que só falam stdio</b></summary>

O `omniget-mcp` vem em toda release e faz a ponte entre stdio e o app aberto.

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
<summary><b>Não conecta</b></summary>

- **`APP_NOT_RUNNING`**: abra o OmniGet e deixe o servidor ligado em **Configurações → IA e agentes**.
- **`UNAUTHORIZED` ou 401**: o token está faltando ou foi revogado. Crie a conexão de novo e cole o trecho novo.
- **Falta uma ferramenta**: a conexão não tem essa permissão. Marque em **Mais opções**.
- **Porta em uso**: o OmniGet tenta de 47720 a 47729; a tela de configurações mostra a porta em uso.

</details>

---

## O que seu agente pode fazer

<p align="center">
  <img src="assets/readme/loop-tools.webp" alt="Loop abre uma caixa de ferramentas vermelha e saem voando chave, filme, nota musical, lupa, vassoura, câmera e microfone em direção a um terminal" width="820" />
</p>

| | |
|---|---|
| **Downloads** | Enfileirar um link ou vinte, listar formatos, esperar, pausar, tentar de novo, ler o diagnóstico quando um falha |
| **Sites e cursos inteiros** | Controlar o navegador embutido, ler uma página dentro de um limite de tokens, baixar um curso em ordem, escrever um conector para um site novo |
| **Arquivos e mídia** | Converter, ler arquivos prontos, buscar na sua biblioteca de livros |
| **Ferramentas de desenvolvimento** | Pasta em um arquivo pronto para prompt, página em Markdown limpo, um site inteiro salvo em arquivos, um pool de proxies rotativos, requisições HTTP, portas, JSON, JWT, hashes, regex, FTP e SFTP |
| **Conversas e feeds** | Ler e responder nas suas conversas e feeds sociais conectados, com a sua própria sessão |
| **Agentes** | Listar workspaces, iniciar e acompanhar jobs, ler diffs, ver aprovações pendentes, controlar o Canvas |
| **Memória** | Consultar e ensinar o que o app lembra entre sessões |
| **Seu computador** | Procurar lixo e montar um plano de limpeza; a execução espera o seu clique |

Os resultados voltam como dados estruturados, os longos são cortados em um limite e salvos em arquivo, e todo erro diz o que fazer em seguida.

---

## Você continua no controle

<p align="center">
  <img src="assets/readme/loop-privacy.webp" alt="Loop sentado em um notebook fechado segurando uma chave, na frente de um escudo com cadeado" width="820" />
</p>

- **Só local.** O servidor escuta em `127.0.0.1` e recusa requisições vindas de páginas web.
- **Um token por ferramenta.** Cada conexão tem o próprio token e só as permissões que você marcar. Revogue uma sem mexer nas outras.
- **O clique é seu, não do agente.** Conexões novas, limpezas e tudo que é escrito na sua conta do Telegram esperam por você na janela do OmniGet. As outras mensagens e publicações nas suas contas também esperam quando **Perguntar antes** está ligado; a opção vem desligada. Um agente nunca aprova o próprio pedido.
- **Segredos ficam onde estão.** Cookies, tokens e chaves nunca são devolvidos a um agente.
- **Sem conta e sem telemetria** sobre o que você baixa. O OmniGet acessa a internet para os sites que você pede, para atualizações e para o provedor de modelo que você configurou.

---

## O Canvas

<p align="center">
  <img src="assets/readme/loop-canvas.webp" alt="Loop segura quatro cordas coloridas que chegam a quatro janelas de terminal ao redor" width="820" />
</p>

Um quadro onde Claude Code, Codex, Gemini CLI, OpenCode ou um modelo local rodam lado a lado em terminais. Puxe uma corda e dois agentes conversam. Ligue o **Modo Lead** e um agente recruta e coordena os outros. Os limites de uso de cada conta ficam na borda da tela.

<p align="center">
  <img src="assets/readme/canvas.webp" alt="O Canvas com um terminal de agente que corrigiu um teste que falhava, um segundo terminal mostrando o teste passando e uma nota com o plano, ligados por cordas" width="860" />
</p>

---

## O downloader

<p align="center">
  <img src="assets/readme/loop-downloader.webp" alt="Um elo de corrente se quebra e uma claquete, uma nota musical, uma foto e livros voam até o Loop, que os pega" width="820" />
</p>

Cole um link, escolha a qualidade, aperte Enter. Ainda sem link? Digite algumas palavras na mesma barra para buscar vídeos.

<p align="center">
  <img src="assets/readme/link-card.webp" alt="A tela inicial depois de colar um link: o título e a duração do vídeo, o botão Baixar vídeo e a escolha entre Automático, Só áudio e Vídeo sem som" width="860" />
</p>

**Qualidade e mais** abre o resto: só áudio ou vídeo sem som, o idioma do áudio quando o vídeo tem mais de um, a pasta, só um trecho do vídeo ou um horário para começar depois.

<p align="center">
  <img src="assets/readme/downloads.webp" alt="A tela Downloads com três downloads concluídos, cada um com Abrir e Mostrar na pasta" width="860" />
</p>

| | |
|---|---|
| **Vídeo e áudio** | Extratores próprios para YouTube, Instagram, TikTok, X, Reddit, Bilibili, Twitch, Vimeo e outros, mais todos os sites que o [yt-dlp](https://github.com/yt-dlp/yt-dlp) suporta. Até 4K, com o formato de vídeo **Mais compatível** nas Configurações para players que não abrem codecs novos, ou áudio em M4A, MP3, Opus, FLAC, WAV |
| **Galerias** | Galerias e perfis inteiros pelo [gallery-dl](https://github.com/mikf/gallery-dl) |
| **Arquivos** | Links magnet e `.torrent`, links diretos em partes paralelas, streams HLS, gravação de lives |
| **Papers e modelos** | Links do arXiv salvam o PDF e uma cópia em Markdown com as fórmulas em LaTeX, pronta para o seu agente. Arquivos de modelos e datasets do Hugging Face e anexos de releases do GitHub, com retomada |
| **Telegram** | Mensagens, álbuns, intervalos e conversas inteiras com a sua própria conta |
| **A fila** | Retoma, tenta de novo com espera crescente, regras por site, canais seguidos, limite de velocidade, pool de proxies, sobrevive a um reinício |
| **Extensão de navegador** | Chrome, Edge, Brave e Firefox: mande uma página ou a mídia dela para o OmniGet com o seu login |

yt-dlp, FFmpeg, aria2 e gallery-dl se instalam e se atualizam sozinhos. Sem Python, sem PATH, sem terminal.

Só quer esta parte? **Configurações → Aparência → Só downloads** esconde as Ferramentas e o Canvas.

---

## Fique com o que é seu

<p align="center">
  <img src="assets/readme/loop-courses.webp" alt="Loop carrega uma pilha de aulas numeradas, livros e um PDF em direção a um notebook com uma pasta na tela" width="820" />
</p>

O OmniGet nasceu para guardar os cursos que as pessoas tinham pagado, e continua fazendo isso.

- **Cursos que você comprou.** Abra o curso no navegador embutido, entre com a sua conta e marque as aulas. Elas descem em ordem, com as legendas e os documentos. Rode de novo depois e só o que falta é baixado.
- **Assista offline.** O Video Player transforma a pasta em curso: subpastas viram módulos, PDFs e código ficam junto da aula, e ele lembra em que aula você parou.
- **Ou peça ao seu agente.** O mesmo downloader é um conjunto de ferramentas MCP, então `baixe este curso em ordem` é uma frase.
- **Seus arquivos, seu disco.** Tudo cai numa pasta que você escolhe, em formatos que qualquer player abre. Sem conta, sem cópia na nuvem, nada para renovar.
- **A sua própria sessão.** O OmniGet abre só o que o seu login já abre. Aulas com proteção contra cópia ficam na lista, marcadas como **Protegido**, e são puladas.

O passo a passo está no [guia do Global Downloader](https://getomniget.com/docs/global-downloader).

---

## Ferramentas

<p align="center">
  <img src="assets/readme/tools-hub.webp" alt="A tela Ferramentas com cartões agrupados em Mídia e Baixar" width="860" />
</p>

| | |
|---|---|
| **Mídia** | Música · Player de Vídeo · Tube Player · Ler · Fotos |
| **Baixar** | Navegador embutido · Telegram |
| **Criar** | Conversor · PDF · Remover fundo · Captura · Studio · Ditado |
| **Design** | Paleta · Fontes · Ícones · Motion · Quadro · Componentes |
| **Social** | Conversas do celular · Conversas de servidor · Posts curtos · Feed de fotos · Feed de clipes · Fóruns · Murais de pins · Hub de código · Pesquisa |
| **Desenvolvimento** | DevTools · Repo para Prompt · Scrape · API |
| **Sistema** | Transfer · Limpador do Sistema |

<p align="center">
  <img src="assets/readme/cleaner.webp" alt="O Limpador do Sistema mostrando o lixo encontrado, por categoria" width="860" />
</p>

O Limpador do Sistema procura, mostra um plano e só executa depois que você aprova. Os arquivos vão para uma quarentena ou para a Lixeira, e o **Histórico** desfaz.

### Ferramentas rápidas

<p align="center">
  <img src="assets/readme/loop-quick-tools.webp" alt="Loop pendurado de cabeça para baixo em uma barra de menus segura aberto um painel pequeno com seis botões redondos" width="820" />
</p>

<p align="center">
  <img src="assets/readme/quick-tools.webp" alt="O painel de ferramentas rápidas: Colar link, Captura, Ditado, Paleta, Portas e Limpador, manter acordado, CPU, memória, disco e rede, os processos mais pesados e o volume de saída" width="380" />
</p>

O Loop fica na barra de menus ou na bandeja. Um clique no ícone abre um painel pequeno: colar um link para baixar, manter o computador acordado, histórico da área de transferência, trechos salvos, monitor do sistema ao vivo, o volume e atalhos para captura, ditado, seletor de cores, portas e limpeza. No Windows, no macOS e no Linux; cada sistema mostra só o que funciona nele. Com o painel fechado, só continua rodando o que você ligou.

---

## Instalar

<p align="center">
  <img src="assets/readme/loop-install.webp" alt="Loop entrega um pacote laranja com um visto verde, na frente de um desktop, um notebook e um terminal antigo" width="820" />
</p>

**[Baixe em getomniget.com](https://getomniget.com/download)**. A página lista o SHA-256 de cada arquivo. As atualizações chegam por dentro do app.

| | |
|---|---|
| **Windows 10 e 11** | Instalador `.exe`, `.exe` portátil, `.msi` |
| **macOS 10.15+** | `.dmg` para Apple Silicon e Intel |
| **Linux** | `.deb`, `.rpm`, `.AppImage` para x86_64 |

No macOS também dá para instalar pelo Homebrew:

```bash
brew tap tonhowtf/tap
brew install --cask omniget
```

No Linux, uma linha escolhe o `.deb`, o `.rpm` ou o AppImage do seu sistema e confere o SHA-256 antes de instalar:

```bash
curl -fsSL https://getomniget.com/install.sh | sh
```

No Linux, uma linha escolhe o `.deb`, o `.rpm` ou o AppImage do seu sistema e confere o SHA-256 antes de instalar:

```bash
curl -fsSL https://getomniget.com/install.sh | sh
```

<details>
<summary>Avisos na primeira abertura e antivírus</summary>

- **macOS:** o app é assinado com um Developer ID e notarizado pela Apple, então abre como qualquer outro app. Cópias anteriores à 1.0.2 não eram: se o Gatekeeper disser que uma delas está "danificada", instale a versão atual.
- **Windows:** o instalador ainda não é assinado, então o SmartScreen mostra uma caixa azul uma vez. Clique em **Mais informações** e depois em **Executar assim mesmo**.
- **AppImage no Linux:** se der erro de libfuse, rode `sudo apt install libfuse2` ou use o `.deb`.
- **Antivírus:** alguns motores marcam builds novas de Windows sem assinatura por engano. Compare o SHA-256 do arquivo com o `SHA256SUMS` e reporte o falso positivo ao fabricante. Não desligue o antivírus.

</details>

<details>
<summary>Linha de comando</summary>

O `omniget-cli` e o `omniget-mcp` vêm em toda release. Use `--json` para ter uma saída que máquinas leem.

```bash
omniget-cli info <url>                        # título, formatos e tamanho
omniget-cli download <url> -q 1080 -o ~/Videos
omniget-cli batch links.txt -m 3              # uma URL por linha, 3 por vez
omniget-cli convert notes.md --to html
omniget-cli usage --watch 60                  # limites de uso por conta
```

A pasta [`claude-plugin/`](claude-plugin/omniget) é um plugin do Claude Code que baixa e transcreve mídia a partir de um link, com ou sem o app desktop.

</details>

<details>
<summary>Compilar a partir do código</summary>

Você precisa de [Rust](https://rustup.rs/) (versão fixada em `rust-toolchain.toml`), [Node.js](https://nodejs.org/) (veja o `.nvmrc`) e [pnpm](https://pnpm.io/).

```bash
pnpm install
pnpm tauri dev
```

O `pnpm tauri dev` usa um perfil próprio, então nunca mexe em um OmniGet instalado. O `pnpm dev:web` abre a interface em um navegador sem compilar Rust. Leia o [CONTRIBUTING.md](CONTRIBUTING.md) antes de mandar código.

</details>

---

## Perguntas frequentes

<p align="center">
  <img src="assets/readme/loop-faq.webp" alt="Loop lê um livro azul sob uma lâmpada enquanto os pontos de interrogação em volta viram vistos" width="820" />
</p>

### O que é o OmniGet?

Um app de desktop gratuito e de código aberto para Windows, macOS e Linux. A parte principal é um servidor MCP local, que dá ao seu agente de código uma caixa de ferramentas para downloads, mídia, arquivos, suas conversas e o seu computador. Ele também é um downloader sozinho: cole um link e receba o arquivo, ou guarde uma cópia offline de um curso que você comprou.

### O OmniGet é gratuito?

Sim. A licença é GPL-3.0, não precisa de conta e não há telemetria sobre o que você baixa.

### Preciso de um agente de IA para usar o OmniGet?

Não. Cole um link na tela inicial e o arquivo desce; não precisa configurar mais nada. Se você só quer o downloader, **Configurações → Aparência → Só downloads** esconde as Ferramentas e o Canvas.

### Preciso de chave de API ou de plano pago?

Não. Os downloads, as ferramentas e o servidor MCP funcionam sem chave e sem assinatura. Um agente que você conecta roda na conta dele, a que você já usa no Claude Code, no Codex ou no Cursor. Uma chave só é pedida nas partes opcionais que chamam um modelo ou um serviço pago por conta própria, como os resumos, e você escolhe o provedor.

### Quais agentes de IA funcionam com o OmniGet?

Claude Code, Codex, Gemini CLI, Cursor e VS Code se conectam ao servidor MCP por HTTP. O Claude Desktop e outros clientes que só falam stdio usam o adaptador `omniget-mcp`, que vem em toda release. Veja [Conecte em um minuto](#conecte-em-um-minuto).

### O ChatGPT, o Claude na web ou o Grok conseguem usar?

Sim. Em **Configurações → IA e agentes → Conectar a outros apps**, escolha **Na nuvem** ao criar o acesso e depois cole o prompt nessa IA.

### Um agente pode agir no meu computador sem me perguntar?

Só dentro das permissões que você marcou para aquela conexão. O servidor escuta só em `127.0.0.1` e cada conexão tem o próprio token. Uma conexão nova, uma limpeza e tudo que é escrito na sua conta do Telegram sempre esperam o seu clique na janela do OmniGet. As outras mensagens e publicações nas suas contas também esperam quando **Perguntar antes** está ligado nas configurações de conexão; a opção vem desligada, então ligue se der essas permissões. Um agente nunca aprova o próprio pedido. Veja [Você continua no controle](#você-continua-no-controle).

### Preciso instalar yt-dlp, FFmpeg ou Python?

Não. O OmniGet instala e atualiza o yt-dlp, o FFmpeg e o gallery-dl sozinho, e confere o hash de cada ferramenta antes de usar.

### De quais sites o OmniGet baixa?

YouTube, Instagram, TikTok, X, Reddit, Bilibili, Twitch e Vimeo têm extratores próprios, e todo site que o yt-dlp suporta também funciona. Ele ainda baixa galerias pelo gallery-dl, links magnet e arquivos `.torrent`, e links diretos.

### Para onde vão os meus arquivos?

Para a pasta definida em **Configurações → Downloads → Onde os arquivos ficam**. Também dá para escolher a pasta a cada download e separar os arquivos em uma pasta por site.

### Dá para baixar só o áudio, ou só um trecho do vídeo?

Sim. Depois de colar um link, **Qualidade e mais** tem só áudio, vídeo sem som, o idioma do áudio quando o vídeo tem mais de um, e um horário de início e de fim para ficar só com um trecho.

### O OmniGet baixa cursos online?

Sim, os que a sua própria conta consegue abrir. Abra o curso no navegador embutido, entre e escolha as aulas; aulas com proteção contra cópia são marcadas como **Protegido** e puladas. Veja [Fique com o que é seu](#fique-com-o-que-é-seu).

### O OmniGet quebra DRM ou fura paywall?

Não. Ele baixa o que a sua própria sessão já consegue abrir. Veja [Uso justo](#uso-justo).

### Por que o Windows mostra um aviso na primeira vez?

O instalador do Windows ainda não é assinado, então o SmartScreen pergunta uma vez. [Instalar](#instalar) diz onde clicar, e a [página de download](https://getomniget.com/download) lista o SHA-256 de cada arquivo para você conferir o seu. A build de macOS é assinada e notarizada pela Apple e abre sem aviso.

### Como eu atualizo?

As atualizações chegam por dentro do app. As cópias em `.deb`, `.rpm`, Flatpak e portátil não se atualizam sozinhas: elas mandam você para a página de download.

### Qual OmniGet é o original?

Este. Veja [Canais oficiais](#canais-oficiais).

### Como posso ajudar?

Leia o [CONTRIBUTING.md](CONTRIBUTING.md) e o [ARCHITECTURE.md](ARCHITECTURE.md), escolha uma [good first issue](https://github.com/tonhowtf/omniget/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22) ou [traduza a interface](https://hosted.weblate.org/engage/omniget/) pelo navegador.

Mais respostas no [FAQ da documentação](https://getomniget.com/docs/faq).

---

## Canais oficiais

O OmniGet é publicado nestes lugares e em nenhum outro:

| | |
|---|---|
| **Código-fonte e releases** | [github.com/tonhowtf/omniget](https://github.com/tonhowtf/omniget) |
| **Site e downloads** | [getomniget.com](https://getomniget.com) |
| **Homebrew** | `tonhowtf/tap` |
| **Comunidade** | [getomniget.com/community](https://getomniget.com/community) |
| **Autor** | [@tonhowtf](https://github.com/tonhowtf) |

O identificador de aplicativo do original é `wtf.tonho.omniget`, e todo arquivo oficial bate com a lista de SHA-256 da [página de download](https://getomniget.com/download).

Forks são legais pela GPL-3.0 e bem-vindos. São projetos separados, com builds próprias e atualizações próprias, e o autor do OmniGet não tem como corrigir nem responder por eles. Um site, uma página de loja ou um pacote que usa o nome OmniGet e manda você para outro repositório não é nosso. Isso inclui o domínio `omniget.cn` e o endereço `OpenSelena/omniget`, que hoje abre um fork chamado LibreGet. [getomniget.com/forks](https://getomniget.com/forks) separa um do outro.

## Uso justo

O OmniGet baixa o que a sua própria sessão já consegue abrir. Ele não quebra DRM, não fura paywall e não compartilha credenciais. Serve para cópias pessoais e conteúdo que você tem o direito de guardar; os direitos autorais e os termos de cada plataforma são responsabilidade sua. Donos de plataforma: veja o [PLATFORM-OWNERS.md](PLATFORM-OWNERS.md).

## Contribuir

[Guia de contribuição](CONTRIBUTING.md) · [Arquitetura](ARCHITECTURE.md) · [Governança](GOVERNANCE.md) · [Obter ajuda](SUPPORT.md) · [Política de segurança](SECURITY.md) · [Código de conduta](CODE_OF_CONDUCT.md)

[Relatar um problema](https://getomniget.com/contact) · [Traduzir](https://hosted.weblate.org/engage/omniget/) · [Comunidade](https://getomniget.com/community) · [Changelog](CHANGELOG.md) · [Kit de mídia](MEDIA-KIT.md)

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/graphs/contributors"><img src="https://contrib.rocks/image?repo=tonhowtf/omniget&max=48" alt="Pessoas que contribuíram com o OmniGet" /></a>
</p>

<p align="center">
  <a href="https://star-history.com/#tonhowtf/omniget&Date">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=tonhowtf/omniget&type=Date&theme=dark" />
      <img src="https://api.star-history.com/svg?repos=tonhowtf/omniget&type=Date" alt="Estrelas do OmniGet no GitHub ao longo do tempo" width="640" />
    </picture>
  </a>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/graphs/contributors"><img src="https://contrib.rocks/image?repo=tonhowtf/omniget&max=48" alt="Pessoas que contribuíram com o OmniGet" /></a>
</p>

<p align="center">
  <a href="https://star-history.com/#tonhowtf/omniget&Date">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=tonhowtf/omniget&type=Date&theme=dark" />
      <img src="https://api.star-history.com/svg?repos=tonhowtf/omniget&type=Date" alt="Estrelas do OmniGet no GitHub ao longo do tempo" width="640" />
    </picture>
  </a>
</p>

## Política de assinatura de código

Assinatura de código gratuita fornecida pela [SignPath.io](https://about.signpath.io/), certificado da [SignPath Foundation](https://signpath.org/).

- Autor e aprovador: [Antonio Leandro](https://github.com/tonhowtf). Cada versão é aprovada à mão antes de ser assinada.
- Revisão: os pull requests de colaboradores são revisados pelo autor antes do merge.
- Os binários assinados são compilados pelo GitHub Actions, só a partir deste repositório.
- Privacidade: veja a [política de privacidade](https://getomniget.com/privacy). O OmniGet não envia nada a outros sistemas sem você pedir.

## Créditos

Feito sobre [yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org/), [gallery-dl](https://github.com/mikf/gallery-dl), [aria2](https://aria2.github.io/), [librqbit](https://github.com/ikatson/rqbit), [grammers](https://github.com/Lonami/grammers), [whisper.cpp](https://github.com/ggml-org/whisper.cpp), [Tauri](https://tauri.app) e [Svelte](https://svelte.dev). A lista completa, com as licenças, está no [THIRD_PARTY.md](THIRD_PARTY.md).

Loop é o mascote do OmniGet. Fan art é bem-vinda; a arte original não pode ser usada comercialmente nem redistribuída com modificações.

<p align="center">
  <a href="https://getomniget.com/download"><b>Baixe o OmniGet</b></a> · <a href="https://getomniget.com">getomniget.com</a> · <a href="LICENSE">GPL-3.0</a> · Feito por <a href="https://tonho.wtf/projetos/omniget">Antonio Leandro</a>
</p>
