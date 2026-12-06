<h1 align="center">OmniGet</h1>

<h3 align="center">Локальный MCP-сервер для вашего кодинг-агента. Загрузчик для любой ссылки. Одно бесплатное приложение.</h3>

<p align="center">
  Подключите Claude Code, Codex, Cursor, VS Code или Gemini CLI, и ваш агент работает на вашем компьютере, через аккаунты, в которые вы уже вошли.<br/>
  Или просто вставьте ссылку и сохраните видео, музыку, торрент или купленный курс. yt-dlp и FFmpeg устанавливаются сами.
</p>

<p align="center">
  <a href="https://getomniget.com/download"><img src="https://img.shields.io/badge/Download_for_Windows,_macOS_or_Linux-→-F28500?style=for-the-badge" alt="Скачать OmniGet для Windows, macOS или Linux" height="40" /></a>
</p>

<p align="center">
  <sub>Бесплатно и с открытым кодом · Без аккаунта · Работает на вашем компьютере · Сборка для macOS нотаризована Apple · SHA-256 для каждого файла</sub>
</p>

<p align="center">
  <a href="README.md">English</a>
  · <a href="README.pt-BR.md">Português (Brasil)</a>
  · <b>Русский</b>
  · <a href="README.zh-CN.md">简体中文</a>
</p>

<table>
  <tr>
    <th width="50%">Подключить агента</th>
    <th width="50%">Просто скачивать</th>
  </tr>
  <tr>
    <td><img src="assets/readme/agent-connect.gif" alt="OmniGet спрашивает, можно ли подключиться Claude Code, и нажимают «Разрешить»; затем Claude Code просят создать три заметки, и они появляются на холсте OmniGet" /></td>
    <td><img src="assets/readme/paste-link.gif" alt="На главном экране, под маскотом Loop, вставляют ссылку; появляется карточка видео, нажимают «Скачать», и страница «Загрузки» показывает, как загрузка завершается" /></td>
  </tr>
  <tr>
    <td valign="top">Вставьте одну строку, нажмите <b>Разрешить</b> и просите. Агент читает страницы под вашим входом и ваши чаты, собирает папку в один промпт и ставит загрузки в очередь (пока на macOS).<br/><br/><a href="#подключение-за-минуту"><b>Подключение за минуту →</b></a></td>
    <td valign="top">Вставьте ссылку, выберите качество, нажмите Enter. Без терминала, без Python, больше ничего устанавливать не нужно. Курсы с Hotmart, Udemy или Kiwify скачиваются по порядку, под вашим входом.<br/><br/><a href="#загрузчик"><b>Загрузчик →</b></a></td>
  </tr>
</table>

<p align="center">
  Это оригинальный OmniGet. Официальные сборки выходят только из этого репозитория и с <a href="https://getomniget.com">getomniget.com</a>. См. <a href="#официальные-каналы">официальные каналы</a>.
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/releases/latest"><img src="https://img.shields.io/github/v/release/tonhowtf/omniget?style=flat-square&color=F28500&label=release" alt="Последний релиз" /></a>
  <a href="https://github.com/tonhowtf/omniget/releases"><img src="https://img.shields.io/github/downloads/tonhowtf/omniget/total?style=flat-square&color=2AA845" alt="Загрузки на GitHub" /></a>
  <a href="https://github.com/tonhowtf/omniget/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/tonhowtf/omniget/ci.yml?branch=main&style=flat-square&label=CI" alt="Состояние CI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2AA845?style=flat-square" alt="Лицензия GPL-3.0" /></a>
  <a href="https://discord.gg/jgdxyPy7Vn"><img src="https://img.shields.io/badge/chat-community-5865F2?style=flat-square" alt="Чат сообщества" /></a>
</p>

---

## Подключение за минуту

**1.** [Скачайте](https://getomniget.com/download) и откройте OmniGet.

**2.** Вставьте эту строку в Claude Code, Codex, Gemini CLI, Cursor или любой агент, который умеет запускать команды:

```text
Connect to OmniGet: run curl -s "http://127.0.0.1:47720/connect" and follow the steps.
```

**3.** OmniGet выйдет на передний план с названием инструмента и коротким кодом. Сверьте код и нажмите **Разрешить**.

<p align="center">
  <img src="assets/readme/loop-connect.webp" alt="Loop, маскот OmniGet, бьёт по зелёной кнопке с галочкой; кабель с замком соединяет её с терминалом" width="720" />
</p>

Перезапустите инструмент, и инструменты OmniGet появятся. Дальше просто просите:

```text
Собери эту папку в один файл, который можно вставить в промпт, не больше 50 тысяч токенов.
Что занимает порт 3000? Останови.
Скачай этот плейлист как аудио и скажи, когда все файлы будут готовы: <url> (пока на macOS)
Вот 12 ссылок. Поставь их в очередь, дождись и скажи, какие не скачались и почему. (пока на macOS)
```

Только Claude Code? Плагин скачивает и расшифровывает ссылки без настольного приложения:

```text
/plugin marketplace add tonhowtf/omniget
/plugin install omniget@omniget
/omniget:setup
```

ChatGPT, Claude в браузере и Grok тоже подключаются: **Настройки → ИИ и агенты → Подключить к другим приложениям → В облаке**. Настройка вручную для Cursor, VS Code, Codex и Claude Desktop и что делать, если не подключается, описаны в [руководстве по MCP-серверу](https://getomniget.com/docs/mcp-server).

## Что может ваш агент

| | |
|---|---|
| **Загрузки** | Поставить в очередь одну ссылку или двадцать, показать форматы, дождаться, приостановить, повторить, прочитать диагноз при сбое. Загрузки, запущенные агентом, пока работают на macOS |
| **Сайты и курсы целиком** | Управлять встроенным браузером, читать страницу в пределах лимита токенов, скачать курс по порядку, написать коннектор для нового сайта |
| **Файлы и медиа** | Конвертировать, читать готовые файлы, искать по вашей библиотеке книг |
| **Инструменты разработчика** | Папка в один файл для промпта, страница в чистый Markdown, обход сайта с сохранением в файлы, HTTP-запросы, порты, JSON, JWT, хеши, regex, FTP и SFTP |
| **Чаты и ленты** | Читать и отвечать в подключённых чатах и соцлентах, через вашу собственную сессию |
| **Ваш компьютер** | Найти мусор и составить план очистки; запуск ждёт вашего нажатия |

Результаты приходят как структурированные данные, а каждая ошибка говорит, что делать дальше.

## Контроль остаётся у вас

- **Только локально.** Сервер слушает `127.0.0.1` и отклоняет запросы с веб-страниц.
- **Свой токен у каждого инструмента.** У каждого подключения свой токен. Отзовите одно, не трогая остальные.
- **Нажимаете вы, а не агент.** Новые подключения, очистки и всё, что пишется в ваш аккаунт Telegram, ждут вас в окне OmniGet. Включите **Сначала спрашивать**, и остальные сообщения и публикации в ваших аккаунтах тоже будут ждать; по умолчанию эта настройка выключена. Агент не может подтвердить собственный запрос.
- **Секреты остаются на месте.** Cookie, токены и ключи никогда не возвращаются агенту.
- **Без аккаунта и без телеметрии** о том, что вы скачиваете. OmniGet выходит в сеть ради сайтов, которые вы запросили, ради обновлений и ради провайдера модели, которого вы настроили.

Нашли проблему безопасности? Сообщите о ней приватно: [SECURITY.md](SECURITY.md).

## Загрузчик

Вставьте ссылку, выберите качество, нажмите Enter. Ссылки пока нет? Введите несколько слов в ту же строку, чтобы найти видео.

| | |
|---|---|
| **Видео и аудио** | Собственные экстракторы для YouTube, Instagram, TikTok, X, Reddit, Bilibili, Twitch, Vimeo и других, плюс все сайты, которые поддерживает [yt-dlp](https://github.com/yt-dlp/yt-dlp). До 4K или только аудио в M4A, MP3, Opus, FLAC, WAV |
| **Галереи** | Галереи и профили целиком через [gallery-dl](https://github.com/mikf/gallery-dl) |
| **Файлы** | Magnet-ссылки и `.torrent`, прямые ссылки параллельными частями, HLS-потоки, запись прямых эфиров |
| **Статьи и модели** | PDF с arXiv с копией в Markdown, файлы Hugging Face и вложения релизов GitHub, с докачкой |
| **Очередь** | Докачка, повторы с растущей паузой, правила для каждого сайта, отслеживаемые каналы, ограничение скорости, переживает перезапуск |
| **Расширение для браузера** | Chrome, Edge, Brave и Firefox: отправьте страницу или её медиа в OmniGet со своим входом |

yt-dlp, FFmpeg, aria2 и gallery-dl устанавливаются и обновляются сами. Нужна только эта часть? **Настройки → Внешний вид → Только загрузки** скрывает «Инструменты» и Canvas.

<a id="ваше-остаётся-у-вас"></a>

### Курсы, которые вы купили: Hotmart, Udemy, Kiwify

OmniGet появился, чтобы люди могли сохранить курсы, за которые заплатили. Откройте курс во встроенном браузере, войдите под своим аккаунтом и отметьте уроки. Они скачиваются по порядку, вместе с субтитрами и документами, в папку, которую вы выбрали. Уроки с защитой от копирования помечаются **Защищено** и пропускаются. Пошагово в [руководстве по Global Downloader](https://getomniget.com/docs/global-downloader).

<a id="canvas"></a>

## Canvas и инструменты

<p align="center">
  <img src="assets/readme/canvas.webp" alt="Canvas с терминалом агента, который починил падающий тест, вторым терминалом, где тест проходит, и заметкой с планом; их соединяют шнуры" width="860" />
</p>

**Canvas** это доска, на которой Claude Code, Codex, Gemini CLI, OpenCode или локальная модель работают рядом в терминалах. Протяните шнур, и два агента смогут общаться. Включите **режим Lead**, и один агент будет набирать остальных и координировать их.

<a id="инструменты"></a>

**Инструменты** это небольшие приложения в том же окне, и большинство из них тоже инструменты MCP: плееры для музыки и видео, читалка, конвертер, PDF, запись экрана, диктовка, мастерская цветов и шрифтов, клиенты для ваших чатов и лент, инструменты разработчика, очистка системы, которая показывает план перед запуском, и быстрые инструменты в строке меню или в трее. У каждого есть страница в [документации](https://getomniget.com/docs/superpowers).

## Установка

**[Скачать на getomniget.com](https://getomniget.com/download)**. На странице указан SHA-256 каждого файла. Обновления приходят внутри приложения.

| | |
|---|---|
| **Windows 10 и 11** | Установщик `.exe`, портативный `.exe`, `.msi` |
| **macOS 10.15+** | `.dmg` для Apple Silicon и Intel или `brew install --cask tonhowtf/tap/omniget` |
| **Linux x86_64** | `.deb`, `.rpm`, `.AppImage` или `curl -fsSL https://getomniget.com/install.sh \| sh` |

<details>
<summary>Предупреждения при первом запуске и антивирус</summary>

- **Windows:** установщик пока не подписан, поэтому SmartScreen один раз показывает синее окно. Нажмите **Подробнее**, затем **Выполнить в любом случае**.
- **macOS:** приложение подписано сертификатом Developer ID и нотаризовано Apple. Копии старше 1.0.2 подписаны не были: если Gatekeeper называет такую «повреждённой», установите текущую версию.
- **AppImage в Linux:** при ошибке libfuse выполните `sudo apt install libfuse2` или возьмите `.deb`.
- **Антивирус:** некоторые движки по ошибке помечают новые неподписанные сборки для Windows. Сравните SHA-256 файла с `SHA256SUMS` и сообщите производителю о ложном срабатывании. Не отключайте антивирус.

</details>

<details>
<summary>Командная строка и сборка из исходников</summary>

`omniget-cli` и `omniget-mcp` входят в каждый релиз; см. [руководство по командной строке](https://getomniget.com/docs/cli).

```bash
omniget-cli download <url> -q 1080 -o ~/Videos
```

Для сборки нужны [Rust](https://rustup.rs/), [Node.js](https://nodejs.org/) и [pnpm](https://pnpm.io/). `pnpm tauri dev` использует отдельный профиль и не трогает установленный OmniGet. Перед отправкой кода прочитайте [CONTRIBUTING.md](CONTRIBUTING.md).

```bash
pnpm install
pnpm tauri dev
```

</details>

## Частые вопросы

### Может ли OmniGet скачать мой курс с Hotmart, Udemy или Kiwify?

Да, те уроки, которые открывает ваш собственный аккаунт. Откройте курс в разделе **Курсы и сайты**, войдите и отметьте уроки. Уроки с защитой от копирования (DRM) помечаются **Защищено** и пропускаются, и никакая настройка этого не меняет. См. [руководство по Global Downloader](https://getomniget.com/docs/global-downloader).

### Где его скачать и какой OmniGet оригинальный?

На [getomniget.com/download](https://getomniget.com/download) и в релизах этого репозитория. Всё остальное, что использует это название, это отдельный проект. См. [Официальные каналы](#официальные-каналы).

### Windows или мой антивирус показывает предупреждение. Это безопасно?

Установщик для Windows пока не подписан, поэтому SmartScreen один раз спрашивает, а некоторые антивирусные движки помечают его по ошибке. Сравните SHA-256 своего файла со списком на странице загрузки. Сборка для macOS подписана и нотаризована Apple; если macOS называет её «повреждённой», эта копия старше 1.0.2. См. [Установка](#установка).

### Загрузка, которая раньше работала, теперь не проходит. Что делать?

Сайты меняются. Откройте **Настройки → Дополнительно**, обновите yt-dlp в разделе **Движок загрузки (yt-dlp, FFmpeg)** и попробуйте ещё раз. Если сайт просит войти или подтвердить возраст, используйте вход из своего браузера. Если yt-dlp или FFmpeg не устанавливается или не обновляется, **Дополнительно** на той же странице позволяет указать свою копию. Подробнее в [устранении неполадок](https://getomniget.com/docs/troubleshooting).

### Куда делись плагины?

Теперь они часть приложения. Курсы находятся в разделе **Курсы и сайты**, а Telegram и остальные стали карточками на странице **Инструменты**.

### Нужен ли ИИ-агент, ключ API или платный тариф?

Нет. Вставьте ссылку на главном экране, и файл скачается. Агент, которого вы подключаете, работает под аккаунтом, которым вы уже пользуетесь в Claude Code, Codex или Cursor.

### Есть ли версия для Android или iOS?

Нет. OmniGet это настольное приложение для Windows, macOS и Linux.

Больше ответов в [FAQ документации](https://getomniget.com/docs/faq) и в [устранении неполадок](https://getomniget.com/docs/troubleshooting).

## Официальные каналы

OmniGet публикуется в этих местах и больше нигде:

| | |
|---|---|
| **Исходный код и релизы** | [github.com/tonhowtf/omniget](https://github.com/tonhowtf/omniget) |
| **Сайт и загрузки** | [getomniget.com](https://getomniget.com) |
| **Homebrew** | `tonhowtf/tap` |
| **Сообщество** | [getomniget.com/community](https://getomniget.com/community) |
| **Автор** | Antonio Leandro: [GitHub](https://github.com/tonhowtf) · [Instagram](https://www.instagram.com/tonhowtf/) · [X](https://x.com/tonhowtf) |

У оригинала идентификатор приложения `wtf.tonho.omniget`, и каждый официальный файл совпадает со списком SHA-256 на [странице загрузки](https://getomniget.com/download).

Форки законны по GPL-3.0 и приветствуются, но это отдельные проекты. Сайт, страница в магазине приложений или пакет, который использует название OmniGet и ведёт в другой репозиторий, не наш. Это относится и к домену `omniget.cn`, и к адресу `OpenSelena/omniget`, который теперь открывает другой проект. [getomniget.com/forks](https://getomniget.com/forks) объясняет, где какой.

## Добросовестное использование

OmniGet скачивает то, что ваша собственная сессия уже может открыть. Он не обходит DRM, не взламывает платный доступ и не передаёт учётные данные. Он предназначен для личных копий и контента, который вы вправе хранить; за соблюдение авторских прав и условий каждой платформы отвечаете вы. Владельцам платформ: см. [PLATFORM-OWNERS.md](PLATFORM-OWNERS.md).

## Участие

[Руководство для участников](CONTRIBUTING.md) · [Архитектура](ARCHITECTURE.md) · [Управление проектом](GOVERNANCE.md) · [Получить помощь](SUPPORT.md) · [Политика безопасности](SECURITY.md) · [Кодекс поведения](CODE_OF_CONDUCT.md) · [Список изменений](CHANGELOG.md) · [Медиа-кит](MEDIA-KIT.md)

Интерфейс переводят волонтёры на [Hosted Weblate](https://hosted.weblate.org/engage/omniget/), который бесплатно размещает OmniGet как свободный проект. Выберите там свой язык и переводите прямо в браузере.

<p align="center">
  <a href="https://hosted.weblate.org/engage/omniget/"><img src="https://hosted.weblate.org/widget/omniget/frontend-json/svg-badge.svg" alt="Состояние перевода на Hosted Weblate" /></a>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/graphs/contributors"><img src="https://contrib.rocks/image?repo=tonhowtf/omniget&max=48" alt="Люди, которые внесли вклад в OmniGet" /></a>
</p>

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

- Authors and approvers: [Antonio Leandro](https://github.com/tonhowtf). Every release is approved by hand before it is signed.
- Reviewers: pull requests from contributors are reviewed by the author before they are merged.
- Signed binaries are built by GitHub Actions from this repository only.
- Privacy: see the [privacy policy](https://getomniget.com/privacy). OmniGet sends nothing to other systems unless you ask it to.

## Благодарности

Построено на [yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org/), [gallery-dl](https://github.com/mikf/gallery-dl), [aria2](https://aria2.github.io/), [librqbit](https://github.com/ikatson/rqbit), [grammers](https://github.com/Lonami/grammers), [whisper.cpp](https://github.com/ggml-org/whisper.cpp), [Tauri](https://tauri.app) и [Svelte](https://svelte.dev). Полный список с лицензиями в [THIRD_PARTY.md](THIRD_PARTY.md).

При поддержке [Greptile](https://www.greptile.com) · [Icons8](https://icons8.com) · [LowPing](https://www.lowping.com.br) · [SignPath Foundation](https://signpath.org) · [Weblate](https://weblate.org).

<p align="center">
  <img src="assets/readme/loop-install.webp" alt="Loop, маскот OmniGet, протягивает оранжевую посылку с зелёной галочкой" width="420" />
</p>

Loop это маскот OmniGet. Фан-арт приветствуется; оригинальные изображения нельзя использовать в коммерческих целях или распространять в изменённом виде.

<p align="center">
  <a href="https://getomniget.com/download"><b>Скачать OmniGet</b></a> · <a href="https://getomniget.com">getomniget.com</a> · <a href="LICENSE">GPL-3.0</a> · Автор: <a href="https://tonho.wtf/en/projetos/omniget">Antonio Leandro</a> · <a href="https://www.instagram.com/tonhowtf/">@tonhowtf в Instagram</a>
</p>
