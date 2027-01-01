<p align="center">
  <a href="https://getomniget.com"><img src="assets/readme/hero.webp" alt="OmniGet: вставьте ссылку и сохраните файл. Маскот Loop держит загрузку в папке рядом с окном приложения" width="100%" /></a>
</p>

<p align="center">
  <b>Бесплатный загрузчик с открытым кодом для Windows, macOS и Linux.</b><br/>
  Видео, музыка, галереи, торренты и купленные вами курсы, <a href="https://getomniget.com/facts">более 1000 сайтов</a>. Им может пользоваться и ваш кодинг-агент.
</p>

<p align="center">
  <a href="https://getomniget.com/download"><img src="https://img.shields.io/badge/%D0%A1%D0%BA%D0%B0%D1%87%D0%B0%D1%82%D1%8C_OmniGet-F28500?style=for-the-badge" alt="Скачать OmniGet" height="38" /></a>
</p>

<p align="center">
  <sub>Windows · macOS · Linux &nbsp;|&nbsp; Без аккаунта, рекламы и телеметрии &nbsp;|&nbsp; GPL-3.0</sub>
</p>

<p align="center">
  <a href="README.md">English</a>
  · <a href="README.es.md">Español</a>
  · <a href="README.ja.md">日本語</a>
  · <a href="README.pt-BR.md">Português (Brasil)</a>
  · <b>Русский</b>
  · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <sub>СПОНСОР</sub><br/>
  <a href="https://www.swiftproxy.net/?ref=omniget"><picture><source media="(prefers-color-scheme: dark)" srcset="assets/readme/swiftproxy-dark.png" /><img src="assets/readme/swiftproxy.png" alt="Swiftproxy" height="48" /></picture></a><br/>
  <sub>Резидентные прокси для сбора данных в вебе и автоматизации браузера. Бесплатный тест и скидка 10% по коду <b>PROXY90</b>.</sub>
</p>

<p align="center">
  <img src="assets/readme/download.webp" alt="Запись приложения: вставляют ссылку, появляется карточка видео, выбирают 1080p, загрузка завершается" width="100%" /><br/>
  <sub>Big Buck Bunny в 1080p, от ссылки до готового файла. Там, где запись ускорена, в углу показан множитель.</sub>
</p>

<p align="center">
  <a href="https://github.com/tonhowtf/omniget/releases/latest"><img src="https://img.shields.io/github/v/release/tonhowtf/omniget?style=flat-square&color=F28500&label=release" alt="Latest release" /></a>
  <a href="https://github.com/tonhowtf/omniget/releases"><img src="https://img.shields.io/github/downloads/tonhowtf/omniget/total?style=flat-square&color=2AA845" alt="GitHub Downloads" /></a>
  <a href="https://github.com/tonhowtf/omniget/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/tonhowtf/omniget/ci.yml?branch=main&style=flat-square&label=CI" alt="CI status" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-2AA845?style=flat-square" alt="License GPL-3.0" /></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/tonhowtf/omniget"><img src="https://api.scorecard.dev/projects/github.com/tonhowtf/omniget/badge?style=flat-square" alt="OpenSSF Scorecard" /></a>
  <a href="https://discord.gg/jgdxyPy7Vn"><img src="https://img.shields.io/badge/chat-community-5865F2?style=flat-square" alt="Community chat" /></a>
</p>

<a id="загрузчик"></a>

## Вставьте ссылку. Сохраните файл.

- **Видео и аудио** с YouTube, Instagram, TikTok, X, Reddit, Bilibili, Twitch, Vimeo и всех сайтов, которые поддерживает [yt-dlp](https://github.com/yt-dlp/yt-dlp). До 4K или только звук в M4A, MP3, Opus, FLAC и WAV.
- **Курсы, которые вы купили** на Hotmart или Udemy: по порядку, с субтитрами и документами. Уроки с защитой от копирования помечаются и пропускаются.
- **Галереи, торренты и файлы.** Профили целиком через gallery-dl, magnet-ссылки, многопоточная загрузка по прямым ссылкам и прямые эфиры.
- **Очередь, которая переживает перезапуск**: докачка, повторы, ограничение скорости и правила для каждого сайта.

Нет ссылки? Введите несколько слов в ту же строку и ищите. Переходите с yt-dlp, JDownloader или 4K Video Downloader? [Посмотрите сравнения, в том числе где OmniGet проигрывает](https://getomniget.com/benchmark) (на английском).

### Весь плейлист за один раз

<p align="center">
  <img src="assets/readme/playlist.webp" alt="Запись приложения: вставляют ссылку на плейлист, все 17 фильмов отмечены, очередь запускается и доходит до конца" width="100%" /><br/>
  <sub>17 свободных фильмов Blender в 720p, загружены по одной ссылке.</sub>
</p>

<a id="подключение-за-минуту"></a>

## Ваш агент тоже скачивает

<p align="center">
  <img src="assets/readme/agent.webp" alt="Запись: Claude Code просят скачать три фильма, и очередь OmniGet загружает все три" width="100%" /><br/>
  <sub>Реальный запуск. Терминал воссоздан по журналу самого Claude Code, OmniGet — запись экрана.</sub>
</p>

Откройте OmniGet и вставьте эту строку в Claude Code, Codex, Gemini CLI, Cursor или любой агент, который выполняет команды:

```text
Connect to OmniGet: run curl -s "http://127.0.0.1:47720/connect" and follow the steps.
```

OmniGet выйдет на передний план с названием инструмента и коротким кодом. **Убедитесь, что агент показывает тот же код**, и нажмите **Разрешить**.

MCP-сервер работает на вашем компьютере и отклоняет запросы с веб-страниц. Каждый инструмент получает свой токен, а вы выбираете, что ему доступно: загрузки, встроенный браузер или аккаунты, в которые вы вошли. **Загрузки, запущенные агентом, пока работают только на macOS.**

[Всё, что может ваш агент](https://getomniget.com/docs/mcp-server) · [Настройка вручную](https://getomniget.com/docs/mcp-client) · [Плагин для Claude Code](https://getomniget.com/docs/claude-plugin)

<a id="управление-другим-пк"></a>

## Другой ваш ПК в один клик

<table>
  <tr>
    <td width="50%"><img src="assets/readme/control-another-pc.webp" alt="Экран управления другим ПК с тремя компьютерами, найденными в сети" /></td>
    <td width="50%"><img src="assets/readme/projects-in-sync.webp" alt="Вкладка проектов: папки, одинаковые на двух компьютерах" /></td>
  </tr>
</table>

Смотрите и используйте другой компьютер в своей сети, со звуком, файлами и всеми мониторами, и держите один и тот же проект на обоих. Они общаются напрямую: без аккаунта, без сервера посередине, без ограничения по времени. Компьютером с Linux можно управлять только в сеансе X11. [Как это работает](https://getomniget.com/docs/control-another-pc)

<a id="canvas"></a>

## Доска для ваших агентов

<p align="center">
  <img src="assets/readme/canvas.webp" alt="Canvas с тремя терминалами агентов: один исправил падающий тест, второй проверил исправление и попросил ещё один тест, третий обновил заметки" width="100%" />
</p>

Claude Code, Codex, Gemini CLI, OpenCode или локальная модель рядом друг с другом. Протяните шнур, и два агента смогут общаться.

<a id="инструменты"></a>

В том же окне есть [небольшие инструменты](https://getomniget.com/docs/superpowers): конвертер, субтитры, захват экрана, PDF, музыка, читалка и очистка, которая показывает план перед запуском.

## Установка

**[Скачать OmniGet](https://getomniget.com/download)** · [Руководство по установке](https://getomniget.com/docs/install) · [Устранение неполадок](https://getomniget.com/docs/troubleshooting)

| Система | Файл |
|---|---|
| **Windows 10 и 11, 64-разрядные (x64)** | Запустите установщик `.exe` или `.msi`. Для портативной версии сначала распакуйте `.zip`. |
| **Windows 11 на Arm (arm64)** | Выберите файл, в названии которого есть `arm64`. Эти файлы пока не подписаны. Приложение не обновляется само и не сообщает о новых версиях, поэтому проверяйте страницу загрузки. |
| **macOS 10.15+** | Выберите `.dmg` для вашего процессора Apple Silicon или Intel. Перетащите OmniGet в папку «Программы». |
| **Linux x86_64** | Для Debian и Ubuntu выберите `.deb`, для Fedora и openSUSE — `.rpm`, для остальных дистрибутивов — `.AppImage`. |

Перед запуском [сверьте SHA-256](https://getomniget.com/docs/install#check-the-hash) со значением рядом с именем файла на странице загрузки. Если при обновлении возникает [ошибка проверки подписи](https://getomniget.com/docs/troubleshooting#update-signature-error), остановите обновление.

После начальной настройки откройте **Настройки → Дополнительно → Движок загрузки (yt-dlp, FFmpeg)**. Нажмите **Установить** рядом с каждым недостающим инструментом. FFmpeg объединяет видео и звук.

<details>
<summary>Предупреждения при первом запуске и антивирус</summary>

- **Windows** может показать предупреждение: установщик x64 пока не подписан. Оставьте защиту включённой. Если источник неясен или хеш не совпадает, не запускайте файл.
- Сборка для **macOS** подписана и прошла нотариальную проверку Apple. Если система сообщает, что приложение [повреждено](https://getomniget.com/docs/troubleshooting#macos-the-app-is-damaged), не открывайте и не изменяйте эту копию. Скачайте новый DMG для своего Mac и проверьте хеш.
- Для **AppImage в Linux** может потребоваться FUSE. Если в Debian или Ubuntu возникла ошибка libfuse, попробуйте пакет `.deb`.
- Если сработал **антивирус**, оставьте защиту включённой. При [обращении в поддержку](SUPPORT.md) укажите название угрозы и версию файла.

</details>

Проблема осталась? Загляните в [раздел поддержки](SUPPORT.md) или задайте вопрос в [открытом чате](https://getomniget.com/contact#chat). Укажите ОС, версию OmniGet и текст ошибки без личных данных. Не публикуйте файлы cookie, токены или приватные ссылки. [Сообщайте об уязвимостях конфиденциально](SECURITY.md).

[Командная строка](https://getomniget.com/docs/cli) · [Сборка из исходников](CONTRIBUTING.md#setup) · [Частые вопросы](https://getomniget.com/docs/faq)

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
- Signed binaries are built by GitHub Actions from github.com/tonhowtf/omniget only.
- Privacy: see the [privacy policy](https://getomniget.com/privacy). OmniGet checks for app updates when it opens. It sends none of your data to other systems unless you ask it to.

## Благодарности

Построено на [yt-dlp](https://github.com/yt-dlp/yt-dlp), [FFmpeg](https://ffmpeg.org/), [gallery-dl](https://github.com/mikf/gallery-dl), [aria2](https://aria2.github.io/), [librqbit](https://github.com/ikatson/rqbit), [grammers](https://github.com/Lonami/grammers), [whisper.cpp](https://github.com/ggml-org/whisper.cpp), [Tauri](https://tauri.app) и [Svelte](https://svelte.dev). Полный список с лицензиями в [THIRD_PARTY.md](THIRD_PARTY.md).

При поддержке [Algolia DocSearch](https://docsearch.algolia.com) · [Codacy](https://www.codacy.com) · [Codecov](https://about.codecov.io) · [CodeRabbit](https://www.coderabbit.ai) · [DeepSource](https://deepsource.com) · [Greptile](https://www.greptile.com) · [Qodo](https://www.qodo.ai) · [SonarQube Cloud](https://www.sonarsource.com/products/sonarqube/cloud/) · [Sourcery](https://www.sourcery.ai) · [TestingBot](https://testingbot.com) · [VPSDime](https://vpsdime.com/?utm_source=omniget) · [Weblate](https://weblate.org).

Хостинг предоставлен [Simafri](https://www.simafri.com/en/managed-vps/): документация и сервисы сообщества OmniGet работают на отдельном защищённом управляемом VPS, предоставленном проекту. Simafri отвечает за ночные резервные копии, обновления системы и мониторинг.

[InstallBuilder](https://installbuilder.com/) предоставил проекту бесплатную лицензию. Мы проверили его на macOS; официальные установщики по-прежнему собирает Tauri.

Хорошо сочетается с [nekodrop](https://github.com/zheznanohana/nekodrop): отправьте готовую загрузку с ПК на Windows на iPhone. [Другие программы](https://getomniget.com/docs/works-with).

<p align="center">
  <img src="assets/readme/loop-install.webp" alt="Loop, маскот OmniGet, протягивает оранжевую посылку с зелёной галочкой" width="420" />
</p>

Loop это маскот OmniGet. Фан-арт приветствуется; оригинальные изображения нельзя использовать в коммерческих целях или распространять в изменённом виде.

<p align="center">
  <a href="https://getomniget.com/download"><b>Скачать OmniGet</b></a> · <a href="https://getomniget.com">getomniget.com</a> · <a href="LICENSE">GPL-3.0</a> · Автор: <a href="https://tonho.wtf/en/projetos/omniget">Antonio Leandro</a> · <a href="https://www.instagram.com/tonhowtf/">@tonhowtf в Instagram</a>
</p>
