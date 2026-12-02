<h1 align="center">OmniGet</h1>

<p align="center">
  <a href="README.md">English</a>
  · <a href="README.pt-BR.md">Português (Brasil)</a>
  · <b>Русский</b>
  · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="https://getomniget.com"><img src="assets/readme/loop-mcp-hero.gif" alt="Loop, маскот OmniGet, летит верхом на оранжевой вилке, а её кабели тянутся к трём окнам терминала" width="820" /></a>
</p>

<h3 align="center">Локальный MCP-сервер для вашего кодинг-агента. Загрузчик для любой ссылки. Одно бесплатное приложение.</h3>

<p align="center">
  Подключите Claude Code, Codex, Cursor, VS Code или Gemini CLI, и ваш агент работает на вашем компьютере, через аккаунты, в которые вы уже вошли.<br/>
  Это ещё и самостоятельный загрузчик: вставьте ссылку и сохраните видео, музыку, торрент или купленный курс.
</p>

<p align="center">
  <a href="https://getomniget.com/download"><img src="https://img.shields.io/badge/Download_for_Windows,_macOS_or_Linux-→-F28500?style=for-the-badge" alt="Скачать OmniGet для Windows, macOS или Linux" height="40" /></a>
</p>

<p align="center">
  <sub>Бесплатно и с открытым кодом · Без аккаунта · Работает на вашем компьютере · Сборка для macOS нотаризована Apple · SHA-256 для каждого файла</sub>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/releases/latest"><img src="https://img.shields.io/github/v/release/tonhowtf/omniget?style=flat-square&color=F28500&label=release" alt="Последний релиз" /></a>
  <a href="https://github.com/tonhowtf/omniget/stargazers"><img src="https://img.shields.io/github/stars/tonhowtf/omniget?style=flat-square&color=F28500" alt="Звёзды на GitHub" /></a>
  <a href="https://github.com/tonhowtf/omniget/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/tonhowtf/omniget/ci.yml?branch=main&style=flat-square&label=CI" alt="Состояние CI" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2AA845?style=flat-square" alt="Лицензия GPL-3.0" /></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/tonhowtf/omniget"><img src="https://api.scorecard.dev/projects/github.com/tonhowtf/omniget/badge?style=flat-square" alt="OpenSSF Scorecard" /></a>
  <a href="https://hosted.weblate.org/engage/omniget/"><img src="https://hosted.weblate.org/widget/omniget/frontend-json/svg-badge.svg" alt="Состояние перевода" /></a>
  <a href="https://glama.ai/mcp/servers/tonhowtf/omniget"><img src="https://glama.ai/mcp/servers/tonhowtf/omniget/badges/score.svg" alt="MCP-сервер OmniGet на Glama" height="20" /></a>
  <a href="https://discord.gg/jgdxyPy7Vn"><img src="https://img.shields.io/badge/chat-community-5865F2?style=flat-square" alt="Чат сообщества" /></a>
</p>

<p align="center">
  При поддержке <a href="https://www.coderabbit.ai">CodeRabbit</a> · <a href="https://www.greptile.com">Greptile</a> · <a href="https://icons8.com">Icons8</a> · <a href="https://www.lowping.com.br">LowPing</a> · <a href="https://signpath.org">SignPath</a> · <a href="https://squarecloud.app">Square Cloud</a>
</p>

<p align="center">
  Это оригинальный OmniGet. Официальные сборки выходят только из этого репозитория и с <a href="https://getomniget.com">getomniget.com</a>. См. <a href="#официальные-каналы">официальные каналы</a>.
</p>

<p align="center">
  <a href="#подключение-за-минуту">Подключение агента</a> · <a href="#что-может-ваш-агент">Инструменты агента</a> · <a href="#контроль-остаётся-у-вас">Безопасность</a> · <a href="#canvas">Canvas</a> · <a href="#загрузчик">Загрузчик</a> · <a href="#ваше-остаётся-у-вас">Курсы</a> · <a href="#инструменты">Инструменты</a> · <a href="#установка">Установка</a> · <a href="#частые-вопросы">FAQ</a> · <a href="#официальные-каналы">Официальные каналы</a>
</p>

https://github.com/user-attachments/assets/35f10eaa-8035-4844-9a1d-efb097be1f9a

---

- **Один локальный MCP-сервер вместо десяти.** Подключите Claude Code, Codex, Cursor, VS Code или Gemini CLI одной вставленной строкой и одним кликом.
- **Ваши собственные сессии, никакого облака.** Всё работает локально на `127.0.0.1` в лёгком приложении на Rust/Tauri — ваши куки, токены и файлы остаются на диске.
- **Контроль остаётся у вас.** Отдельный токен на каждый инструмент, точечные разрешения и явное подтверждение в окне OmniGet перед разрушительными действиями.
- **Полноценный нативный загрузчик внутри.** Вставьте ссылку или используйте расширение для браузера для видео, аудио, галерей, торрентов и купленных курсов — переключитесь на **Только загрузки**, если нужен только загрузчик.

---

## Два способа использования

<table>
  <tr>
    <th width="50%">Подключить агента</th>
    <th width="50%">Просто скачивать</th>
  </tr>
  <tr>
    <td><img src="assets/readme/agent-download.gif" alt="Агент просит OmniGet скачать два фильма из Internet Archive; экран загрузок показывает, как каждый проходит путь от очереди до завершения" /></td>
    <td><img src="assets/readme/paste-link.gif" alt="На главном экране вставляют ссылку, появляется карточка видео, нажимают «Скачать видео», и страница «Загрузки» показывает, как загрузка завершается" /></td>
  </tr>
  <tr>
    <td valign="top">Одна вставленная строка подключает Claude Code, Codex, Cursor, VS Code или Gemini CLI. Агент скачивает, расшифровывает, читает страницы под вашим входом и ваши чаты. Новые подключения и очистка ждут вашего нажатия в окне OmniGet.<br/><br/><a href="#подключение-за-минуту"><b>Подключение за минуту →</b></a></td>
    <td valign="top">Вставьте ссылку, выберите качество, нажмите Enter. Видео, аудио, галереи, торренты и курсы, которые вы купили. Без терминала, без Python, больше ничего устанавливать не нужно.<br/><br/><a href="#загрузчик"><b>Загрузчик →</b></a></td>
  </tr>
</table>

Всё приложение за 84 секунды:

https://github.com/user-attachments/assets/35f10eaa-8035-4844-9a1d-efb097be1f9a

---

## Подключение за минуту

<p align="center">
  <img src="assets/readme/loop-connect.webp" alt="Loop бьёт по зелёной кнопке с галочкой; кабель с замком соединяет её с терминалом" width="820" />
</p>

**1.** Откройте OmniGet.

**2.** Вставьте эту строку в Claude Code, Codex, Gemini CLI, Cursor или любой агент, который умеет запускать команды:

```text
Подключись к OmniGet: выполни curl -s "http://127.0.0.1:47720/connect" и следуй шагам.
```

**3.** OmniGet выйдет на передний план с названием инструмента и коротким кодом. Сверьте код и нажмите **Разрешить**.

OmniGet запишет свой сервер и личный токен в конфигурацию этого инструмента. Перезапустите инструмент, и инструменты OmniGet появятся. Удобнее кнопками? **Настройки → ИИ и агенты → Подключить к другим приложениям** делает то же самое: назовите ИИ, выберите, что ему можно делать, и скопируйте подсказку. Та же форма подключает ИИ, который работает в облаке, например ChatGPT, Claude в браузере или Grok: выберите **В облаке**.

<p align="center">
  <img src="assets/readme/mcp-connect.webp" alt="Раздел «Подключить к другим приложениям» в настройках: имя для ИИ, «На этом компьютере» или «В облаке», что ему можно делать, и одна кнопка, которая создаёт доступ и копирует подсказку" width="860" />
</p>

Только Claude Code? Плагин ставится тремя командами и скачивает и расшифровывает ссылки без настольного приложения. Последняя установит yt-dlp и FFmpeg, если их нет:

```text
/plugin marketplace add tonhowtf/omniget
/plugin install omniget@omniget
/omniget:setup
```

Дальше просто просите:

```text
Скачай этот плейлист как аудио и скажи, когда все файлы будут готовы: <url>
Вот 12 ссылок. Поставь их в очередь, дождись и скажи, какие не скачались и почему.
Собери эту папку в один файл, который можно вставить в промпт, не больше 50 тысяч токенов.
Что занимает порт 3000? Останови.
Прочитай сегодняшние сообщения в чате учебной группы и перечисли, на что мне ещё нужно ответить.
Скачай все уроки этого курса по порядку и скажи, какие были пропущены: <url>
```

### Настройка вручную

Сервер работает по MCP через HTTP на `http://127.0.0.1:47720/mcp`. Создайте подключение в **Настройки → ИИ и агенты → Подключить к другим приложениям → Другие параметры**, чтобы получить токен и готовый фрагмент для вашего инструмента.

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
<summary><b>Claude Desktop и другие клиенты, которые умеют только stdio</b></summary>

`omniget-mcp` входит в каждый релиз и связывает stdio с запущенным приложением.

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
<summary><b>Не подключается</b></summary>

- **`APP_NOT_RUNNING`**: откройте OmniGet и оставьте сервер включённым в **Настройки → ИИ и агенты**.
- **`UNAUTHORIZED` или 401**: токена нет или он отозван. Создайте подключение заново и вставьте новый фрагмент.
- **Нет какого-то инструмента**: у подключения нет этого разрешения. Отметьте его в разделе **Другие параметры**.
- **Порт занят**: OmniGet пробует порты с 47720 по 47729; на странице настроек показан тот, что используется.

</details>

---

## Что может ваш агент

<p align="center">
  <img src="assets/readme/loop-tools.webp" alt="Loop открывает красный ящик с инструментами, и из него к терминалу вылетают ключ, плёнка, нота, лупа, метла, камера и микрофон" width="820" />
</p>

| | |
|---|---|
| **Загрузки** | Поставить в очередь одну ссылку или двадцать, показать форматы, дождаться, приостановить, повторить, прочитать диагноз при сбое |
| **Сайты и курсы целиком** | Управлять встроенным браузером, читать страницу в пределах лимита токенов, скачать курс по порядку, написать коннектор для нового сайта |
| **Файлы и медиа** | Конвертировать, читать готовые файлы, искать по вашей библиотеке книг |
| **Инструменты разработчика** | Папка в один файл для промпта, страница в чистый Markdown, обход сайта с сохранением в файлы, пул прокси с ротацией, HTTP-запросы, порты, JSON, JWT, хеши, regex, FTP и SFTP |
| **Чаты и ленты** | Читать и отвечать в подключённых чатах и соцлентах, через вашу собственную сессию |
| **Агенты** | Показать рабочие пространства, запускать задания и следить за ними, читать диффы, видеть ожидающие подтверждения, управлять Canvas |
| **Память** | Вспоминать и дополнять то, что приложение помнит между сессиями |
| **Ваш компьютер** | Найти мусор и составить план очистки; запуск ждёт вашего нажатия |

Результаты приходят как структурированные данные, длинные обрезаются по лимиту и сохраняются в файл, а каждая ошибка говорит, что делать дальше.

---

## Контроль остаётся у вас

<p align="center">
  <img src="assets/readme/loop-privacy.webp" alt="Loop сидит на закрытом ноутбуке с ключом в лапе на фоне щита с замком" width="820" />
</p>

- **Только локально.** Сервер слушает `127.0.0.1` и отклоняет запросы с веб-страниц.
- **Свой токен у каждого инструмента.** У каждого подключения свой токен и только те разрешения, которые вы отметили. Отзовите одно, не трогая остальные.
- **Нажимаете вы, а не агент.** Новые подключения, очистки и всё, что пишется в ваш аккаунт Telegram, ждут вас в окне OmniGet. Остальные сообщения и публикации в ваших аккаунтах тоже ждут, если включено **Сначала спрашивать**; по умолчанию эта настройка выключена. Агент не может подтвердить собственный запрос.
- **Секреты остаются на месте.** Cookie, токены и ключи никогда не возвращаются агенту.
- **Без аккаунта и без телеметрии** о том, что вы скачиваете. OmniGet выходит в сеть ради сайтов, которые вы запросили, ради обновлений и ради провайдера модели, которого вы настроили.

---

## Canvas

<p align="center">
  <img src="assets/readme/loop-canvas.webp" alt="Loop держит четыре цветных шнура, которые тянутся к четырём окнам терминала вокруг" width="820" />
</p>

Доска, на которой Claude Code, Codex, Gemini CLI, OpenCode или локальная модель работают рядом в терминалах. Протяните шнур, и два агента смогут общаться. Включите **режим Lead**, и один агент будет набирать остальных и координировать их. Лимиты использования каждого аккаунта видны у края экрана.

<p align="center">
  <img src="assets/readme/canvas.webp" alt="Canvas с терминалом агента, который починил падающий тест, вторым терминалом, где тест проходит, и заметкой с планом; их соединяют шнуры" width="860" />
</p>

---

## Загрузчик

<p align="center">
  <img src="assets/readme/loop-downloader.webp" alt="Звено цепи разрывается, и хлопушка, нота, фото и книги летят к Loop, который их ловит" width="820" />
</p>

Вставьте ссылку, выберите качество, нажмите Enter. Ссылки пока нет? Введите несколько слов в ту же строку, чтобы найти видео.

<p align="center">
  <img src="assets/readme/link-card.webp" alt="Главный экран после вставки ссылки: название и длительность видео, кнопка «Скачать видео» и выбор между «Авто», «Только аудио» и «Видео без звука»" width="860" />
</p>

**Качество и другое** открывает остальное: только аудио или видео без звука, язык аудио, если у видео их несколько, папка, только фрагмент видео или время, чтобы начать позже.

<p align="center">
  <img src="assets/readme/downloads.webp" alt="Страница «Загрузки» с тремя завершёнными загрузками, у каждой есть «Открыть» и «Показать в папке»" width="860" />
</p>

| | |
|---|---|
| **Видео и аудио** | Собственные экстракторы для YouTube, Instagram, TikTok, X, Reddit, Bilibili, Twitch, Vimeo и других, плюс все сайты, которые поддерживает [yt-dlp](https://github.com/yt-dlp/yt-dlp). До 4K, с форматом видео **Максимальная совместимость** в настройках для плееров, которые не открывают новые кодеки, или только аудио в M4A, MP3, Opus, FLAC, WAV |
| **Галереи** | Галереи и профили целиком через [gallery-dl](https://github.com/mikf/gallery-dl) |
| **Файлы** | Magnet-ссылки и `.torrent`, прямые ссылки параллельными частями, HLS-потоки, запись прямых эфиров |
| **Статьи и модели** | Ссылки arXiv сохраняют PDF и рядом копию в Markdown с формулами в LaTeX, готовую для вашего агента. Файлы моделей и датасетов Hugging Face и вложения релизов GitHub, с докачкой |
| **Telegram** | Сообщения, альбомы, диапазоны и чаты целиком через ваш собственный аккаунт |
| **Очередь** | Докачка, повторы с растущей паузой, правила для каждого сайта, отслеживаемые каналы, ограничение скорости, пул прокси, переживает перезапуск |
| **Расширение для браузера** | Chrome, Edge, Brave и Firefox: отправьте страницу или её медиа в OmniGet со своим входом |

yt-dlp, FFmpeg, aria2 и gallery-dl устанавливаются и обновляются сами. Без Python, без PATH, без терминала.

Нужна только эта часть? **Настройки → Внешний вид → Только загрузки** скрывает «Инструменты» и Canvas.

---

## Ваше остаётся у вас

<p align="center">
  <img src="assets/readme/loop-courses.webp" alt="Loop несёт стопку пронумерованных уроков, книги и PDF к ноутбуку, на экране которого папка" width="820" />
</p>

OmniGet появился, чтобы люди могли сохранить курсы, за которые заплатили, и по-прежнему это делает.

- **Курсы, которые вы купили.** Откройте курс во встроенном браузере, войдите под своим аккаунтом и отметьте уроки. Они скачиваются по порядку, вместе с субтитрами и документами. Запустите ещё раз позже, и скачается только недостающее.
- **Смотрите офлайн.** Video Player превращает папку в курс: подпапки становятся модулями, PDF и код остаются при своём уроке, и он помнит, на каком уроке вы остановились.
- **Или попросите агента.** Тот же загрузчик это набор инструментов MCP, поэтому `скачай этот курс по порядку` это одна фраза.
- **Ваши файлы, ваш диск.** Всё сохраняется в папку, которую вы выбрали, в форматах, которые открывает любой плеер. Без аккаунта, без копии в облаке, ничего не нужно продлевать.
- **Ваша собственная сессия.** OmniGet открывает только то, что уже открывает ваш логин. Уроки с защитой от копирования остаются в списке с пометкой **Защищено** и пропускаются.

Пошагово в [руководстве по Global Downloader](https://getomniget.com/docs/global-downloader).

---

## Инструменты

<p align="center">
  <img src="assets/readme/tools-hub.webp" alt="Страница «Инструменты» с карточками в группах «Медиа» и «Загрузка»" width="860" />
</p>

| | |
|---|---|
| **Медиа** | Music · Видеоплеер · Tube Player · Read · Фото |
| **Загрузка** | Встроенный браузер · Telegram |
| **Создание** | Конвертер · PDF · Удалить фон · Запись · Studio · Диктовка |
| **Дизайн** | Палитра · Шрифты · Иконки · Motion · Доска · Компоненты |
| **Соцсети** | Чаты телефона · Чаты серверов · Короткие посты · Лента фото · Лента клипов · Форумы · Доски пинов · Хаб кода · Исследования |
| **Разработка** | DevTools · Репозиторий в промпт · Scrape · API |
| **Система** | Передача · Очистка системы |

<p align="center">
  <img src="assets/readme/cleaner.webp" alt="«Очистка системы» показывает найденный мусор по категориям" width="860" />
</p>

«Очистка системы» сканирует, показывает план и запускается только после вашего подтверждения. Файлы уходят в карантин или в корзину, а **История** всё отменяет.

### Быстрые инструменты

<p align="center">
  <img src="assets/readme/loop-quick-tools.webp" alt="Loop висит вниз головой на строке меню и держит открытой небольшую панель с шестью круглыми кнопками" width="820" />
</p>

<p align="center">
  <img src="assets/readme/quick-tools.webp" alt="Панель быстрых инструментов: «Ссылка», «Запись», «Диктовка», «Палитра», «Порты» и «Очистка», режим без сна, процессор, память, диск и сеть, самые активные процессы и громкость вывода" width="380" />
</p>

Loop живёт в строке меню или в трее. Один клик по значку открывает небольшую панель: вставить ссылку для загрузки, не давать компьютеру уснуть, история буфера обмена, сохранённые фрагменты текста, монитор системы, громкость и ярлыки для записи экрана, диктовки, выбора цвета, портов и очистки. В Windows, macOS и Linux; каждая система показывает только то, что в ней работает. Когда панель закрыта, работает только то, что вы включили.

---

## Установка

<p align="center">
  <img src="assets/readme/loop-install.webp" alt="Loop протягивает оранжевую посылку с зелёной галочкой на фоне настольного компьютера, ноутбука и старого терминала" width="820" />
</p>

**[Скачать на getomniget.com](https://getomniget.com/download)**. На странице указан SHA-256 каждого файла. Обновления приходят внутри приложения.

| | |
|---|---|
| **Windows 10 и 11** | Установщик `.exe`, портативный `.exe`, `.msi` |
| **macOS 10.15+** | `.dmg` для Apple Silicon и Intel |
| **Linux** | `.deb`, `.rpm`, `.AppImage` для x86_64 |

На macOS можно установить и через Homebrew:

```bash
brew tap tonhowtf/tap
brew install --cask omniget
```

На Linux одна строка выбирает `.deb`, `.rpm` или AppImage для вашей системы и проверяет SHA-256 перед установкой:

```bash
curl -fsSL https://getomniget.com/install.sh | sh
```

На Linux одна строка выбирает `.deb`, `.rpm` или AppImage для вашей системы и проверяет SHA-256 перед установкой:

```bash
curl -fsSL https://getomniget.com/install.sh | sh
```

<details>
<summary>Предупреждения при первом запуске и антивирус</summary>

- **macOS:** приложение подписано сертификатом Developer ID и нотаризовано Apple, поэтому открывается как любое другое. Копии старше 1.0.2 подписаны не были: если Gatekeeper называет такую «повреждённой», установите текущую версию.
- **Windows:** установщик пока не подписан, поэтому SmartScreen один раз показывает синее окно. Нажмите **Подробнее**, затем **Выполнить в любом случае**.
- **AppImage в Linux:** при ошибке libfuse выполните `sudo apt install libfuse2` или возьмите `.deb`.
- **Антивирус:** некоторые движки по ошибке помечают новые неподписанные сборки для Windows. Сравните SHA-256 файла с `SHA256SUMS` и сообщите производителю о ложном срабатывании. Не отключайте антивирус.

</details>

<details>
<summary>Командная строка</summary>

`omniget-cli` и `omniget-mcp` входят в каждый релиз. Добавьте `--json`, чтобы получить вывод для программ.

```bash
omniget-cli info <url>                        # название, форматы и размер
omniget-cli download <url> -q 1080 -o ~/Videos
omniget-cli batch links.txt -m 3              # по одному URL в строке, по 3 одновременно
omniget-cli convert notes.md --to html
omniget-cli usage --watch 60                  # лимиты использования по аккаунтам
```

Папка [`claude-plugin/`](claude-plugin/omniget) содержит плагин для Claude Code, который скачивает и расшифровывает медиа по ссылке, с настольным приложением или без него.

</details>

<details>
<summary>Сборка из исходников</summary>

Нужны [Rust](https://rustup.rs/) (версия закреплена в `rust-toolchain.toml`), [Node.js](https://nodejs.org/) (см. `.nvmrc`) и [pnpm](https://pnpm.io/).

```bash
pnpm install
pnpm tauri dev
```

`pnpm tauri dev` использует отдельный профиль и не трогает установленный OmniGet. `pnpm dev:web` открывает интерфейс в браузере без сборки Rust. Перед отправкой кода прочитайте [CONTRIBUTING.md](CONTRIBUTING.md).

</details>

---

## Частые вопросы

<p align="center">
  <img src="assets/readme/loop-faq.webp" alt="Loop читает синюю книгу под лампочкой, а вопросительные знаки вокруг превращаются в галочки" width="820" />
</p>

### Что такое OmniGet?

Бесплатное приложение с открытым исходным кодом для Windows, macOS и Linux. Его главная часть это локальный MCP-сервер, который даёт вашему агенту набор инструментов для загрузок, медиа, файлов, ваших чатов и вашего компьютера. Это также самостоятельный загрузчик: вставьте ссылку и получите файл или сохраните офлайн-копию купленного курса.

### OmniGet бесплатный?

Да. Лицензия GPL-3.0, учётная запись не нужна, телеметрии о том, что вы скачиваете, нет.

### Нужен ли ИИ-агент, чтобы пользоваться OmniGet?

Нет. Вставьте ссылку на главном экране, и файл скачается; больше ничего настраивать не нужно. Если вам нужен только загрузчик, **Настройки → Внешний вид → Только загрузки** скрывает «Инструменты» и Canvas.

### Нужен ли ключ API или платный тариф?

Нет. Загрузки, инструменты и MCP-сервер работают без ключа и без подписки. Агент, которого вы подключаете, работает под своим аккаунтом, тем, которым вы уже пользуетесь в Claude Code, Codex или Cursor. Ключ запрашивается только для необязательных функций, которые сами обращаются к модели или платному сервису, например для кратких пересказов, и провайдера выбираете вы.

### Какие ИИ-агенты работают с OmniGet?

Claude Code, Codex, Gemini CLI, Cursor и VS Code подключаются к MCP-серверу по HTTP. Claude Desktop и другие клиенты, работающие только через stdio, используют адаптер `omniget-mcp`, который входит в каждый релиз. См. [Подключение за минуту](#подключение-за-минуту).

### Могут ли им пользоваться ChatGPT, Claude в браузере или Grok?

Да. В **Настройки → ИИ и агенты → Подключить к другим приложениям** выберите **В облаке**, когда создаёте доступ, а затем вставьте подсказку в этот ИИ.

### Может ли агент действовать на моём компьютере, не спросив меня?

Только в пределах разрешений, которые вы отметили для этого подключения. Сервер слушает только `127.0.0.1`, и у каждого подключения свой токен. Новое подключение, очистка и всё, что пишется в ваш аккаунт Telegram, всегда ждут вашего клика в окне OmniGet. Остальные сообщения и публикации в ваших аккаунтах тоже ждут, если в настройках подключения включено **Сначала спрашивать**; по умолчанию эта настройка выключена, включите её, если даёте такие разрешения. Агент никогда не может одобрить собственный запрос. См. [Контроль остаётся у вас](#контроль-остаётся-у-вас).

### Нужно ли устанавливать yt-dlp, FFmpeg или Python?

Нет. OmniGet сам устанавливает и обновляет yt-dlp, FFmpeg и gallery-dl и проверяет хеш каждого инструмента перед использованием.

### С каких сайтов OmniGet может скачивать?

Для YouTube, Instagram, TikTok, X, Reddit, Bilibili, Twitch и Vimeo есть собственные экстракторы, и работают все сайты, которые поддерживает yt-dlp. Он также скачивает галереи через gallery-dl, magnet-ссылки и файлы `.torrent`, а также прямые ссылки.

### Куда сохраняются мои файлы?

В папку, указанную в **Настройки → Загрузки → Куда сохранять файлы**. Можно также выбирать папку при каждой загрузке и раскладывать файлы по отдельной папке для каждого сайта.

### Можно ли скачать только аудио или только часть видео?

Да. После вставки ссылки в **Качество и другое** есть только аудио, видео без звука, язык аудио, если у видео их несколько, и время начала и конца, чтобы оставить только фрагмент.

### Скачивает ли OmniGet онлайн-курсы?

Да, те, что открывает ваш собственный аккаунт. Откройте курс во встроенном браузере, войдите и выберите уроки; уроки с защитой от копирования помечаются **Защищено** и пропускаются. См. [Ваше остаётся у вас](#ваше-остаётся-у-вас).

### Обходит ли OmniGet DRM или платный доступ?

Нет. Он скачивает то, что ваша собственная сессия уже может открыть. См. [Добросовестное использование](#добросовестное-использование).

### Почему Windows показывает предупреждение при первом запуске?

Установщик для Windows пока не подписан, поэтому SmartScreen один раз спрашивает. В разделе [Установка](#установка) сказано, что нажать, а на [странице загрузки](https://getomniget.com/download) указан SHA-256 каждого файла, чтобы вы могли проверить свой. Сборка для macOS подписана и нотаризована Apple и открывается без предупреждения.

### Как обновиться?

Обновления приходят внутри приложения. Копии из `.deb`, `.rpm`, Flatpak и портативная версия сами не обновляются: они направляют вас на страницу загрузки.

### Какой OmniGet оригинальный?

Этот. См. [Официальные каналы](#официальные-каналы).

### Как я могу помочь?

Прочитайте [CONTRIBUTING.md](CONTRIBUTING.md) и [ARCHITECTURE.md](ARCHITECTURE.md), выберите [good first issue](https://github.com/tonhowtf/omniget/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22) или [переведите интерфейс](https://hosted.weblate.org/engage/omniget/) прямо в браузере.

Больше ответов в [FAQ документации](https://getomniget.com/docs/faq).

---

## Официальные каналы

OmniGet публикуется в этих местах и больше нигде:

| | |
|---|---|
| **Исходный код и релизы** | [github.com/tonhowtf/omniget](https://github.com/tonhowtf/omniget) |
| **Сайт и загрузки** | [getomniget.com](https://getomniget.com) |
| **Homebrew** | `tonhowtf/tap` |
| **Сообщество** | [getomniget.com/community](https://getomniget.com/community) |
| **Автор** | [@tonhowtf](https://github.com/tonhowtf) |

У оригинала идентификатор приложения `wtf.tonho.omniget`, и каждый официальный файл совпадает со списком SHA-256 на [странице загрузки](https://getomniget.com/download).

Форки законны по GPL-3.0 и приветствуются. Это отдельные проекты со своими сборками и своими обновлениями, и автор OmniGet не может их исправлять или отвечать за них. Сайт, страница в магазине приложений или пакет, который использует название OmniGet и ведёт в другой репозиторий, не наш. Это относится и к домену `omniget.cn`, и к адресу `OpenSelena/omniget`, который теперь открывает форк под названием LibreGet. [getomniget.com/forks](https://getomniget.com/forks) объясняет, где какой.

## Добросовестное использование

OmniGet скачивает то, что ваша собственная сессия уже может открыть. Он не обходит DRM, не взламывает платный доступ и не передаёт учётные данные. Он предназначен для личных копий и контента, который вы вправе хранить; за соблюдение авторских прав и условий каждой платформы отвечаете вы. Владельцам платформ: см. [PLATFORM-OWNERS.md](PLATFORM-OWNERS.md).

## Участие

[Руководство для участников](CONTRIBUTING.md) · [Архитектура](ARCHITECTURE.md) · [Управление проектом](GOVERNANCE.md) · [Получить помощь](SUPPORT.md) · [Политика безопасности](SECURITY.md) · [Кодекс поведения](CODE_OF_CONDUCT.md)

[Сообщить о проблеме](https://getomniget.com/contact) · [Перевести](https://hosted.weblate.org/engage/omniget/) · [Сообщество](https://getomniget.com/community) · [Список изменений](CHANGELOG.md) · [Медиа-кит](MEDIA-KIT.md)

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/graphs/contributors"><img src="https://contrib.rocks/image?repo=tonhowtf/omniget&max=48" alt="Люди, которые внесли вклад в OmniGet" /></a>
</p>

<p align="center">
  <a href="https://star-history.com/#tonhowtf/omniget&Date">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=tonhowtf/omniget&type=Date&theme=dark" />
      <img src="https://api.star-history.com/svg?repos=tonhowtf/omniget&type=Date" alt="Рост звёзд OmniGet на GitHub" width="640" />
    </picture>
  </a>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/graphs/contributors"><img src="https://contrib.rocks/image?repo=tonhowtf/omniget&max=48" alt="Люди, которые внесли вклад в OmniGet" /></a>
</p>

<p align="center">
  <a href="https://star-history.com/#tonhowtf/omniget&Date">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=tonhowtf/omniget&type=Date&theme=dark" />
      <img src="https://api.star-history.com/svg?repos=tonhowtf/omniget&type=Date" alt="Рост звёзд OmniGet на GitHub" width="640" />
    </picture>
  </a>
</p>

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

- Authors and approvers: [Antonio Leandro](https://github.com/tonhowtf). Every release is approved by hand before it is signed.
- Reviewers: pull requests from contributors are reviewed by the author before they are merged.
- Signed binaries are built by GitHub Actions from this repository only.
- Privacy: see the [privacy policy](https://getomniget.com/privacy). OmniGet sends nothing to other systems unless you ask it to.

## Благодарности

Построено на [yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org/), [gallery-dl](https://github.com/mikf/gallery-dl), [aria2](https://aria2.github.io/), [librqbit](https://github.com/ikatson/rqbit), [grammers](https://github.com/Lonami/grammers), [whisper.cpp](https://github.com/ggml-org/whisper.cpp), [Tauri](https://tauri.app) и [Svelte](https://svelte.dev). Полный список с лицензиями в [THIRD_PARTY.md](THIRD_PARTY.md).

Loop — маскот OmniGet. Фан-арт приветствуется; оригинальные изображения нельзя использовать в коммерческих целях или распространять в изменённом виде.

<p align="center">
  <a href="https://getomniget.com/download"><b>Скачать OmniGet</b></a> · <a href="https://getomniget.com">getomniget.com</a> · <a href="LICENSE">GPL-3.0</a> · Автор: <a href="https://tonho.wtf/en/projetos/omniget">Antonio Leandro</a>
</p>
