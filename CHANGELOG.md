# Changelog

What changed in each OmniGet release, newest first. Downloads and checksums are on [getomniget.com/download](https://getomniget.com/download).

## 1.0.6 (2027-01-01)

A version of fixes, most of them for Windows. The browser extension updates with Chrome open, TikTok and X search work again, the app survives a frozen FFmpeg, and remote access is stricter.

### New
- **Windows on Arm:** there are now downloads for PCs with an Arm processor. Choose a file with `arm64` in its name. The app does not update itself there yet, so check the download page.

### Improved
- When a site changes, the app really updates yt-dlp, and offers its test version if you already have the newest one.
- Playlists show what is already in your imported yt-dlp history, and you can still download it again.
- A torrent added over a folder that already has part of the files shows "Checking the files you already have".
- System Cleaner asks Windows directly for disks, apps, privacy, tweaks and startup items, instead of opening PowerShell.
- Radio comes back by itself after the internet drops.
- Notifications can be opened, read and closed with the keyboard alone.
- With "Downloads only" on, the menu has a button that shows the tools.
- A download asked for by an agent shows the name of the site and its cover, and YouTube playlists have a cover too.
- On Windows, an agent with permission can take a picture of the app window.
- An agent that asks for a download on Windows or Linux is told why it was refused and what to do. For now, downloads started by an agent work on macOS only.

### Fixed
**Downloads**
- Links ending in .aspx, .php and similar save the file under its real name, instead of download.aspx or a false DRM error. (#591)
- TikTok photo posts download their photos, and "Audio only" saves just the sound.
- The progress bar no longer jumps to 100% at the start of some YouTube downloads.
- Videos in formats that take no cover image, such as AVI, no longer end in an error: the cover stays beside the file.
- "Most compatible" also applies to courses, links sent from the phone and streams from the extension.
- After an unexpected close, torrents and Bilibili lists also come back to the queue, with what you picked.
- Pausing a torrent that was just added pauses it right away.
- When FFmpeg is missing the app says so, instead of saying the video was saved. Refused access is no longer shown as a request to slow down.
- Leftover .part.resume.json files and video parts beside the finished file are now removed.
- An FFmpeg that never answers no longer freezes the app: it says so and lets you install it again.
- When only ffprobe is missing, the app names it instead of blaming FFmpeg.
- "Split by chapters" saves the parts in the download folder. They used to land in the folder of the program.
- A torrent with selected files leaves only those files in the folder.

**Courses**
- Lessons hosted on YouTube or Vimeo keep their name, the course folder and the page they came from.
- Courses with protected lessons list the ones left out, and a fully protected course says so before you start.
- Courses with names Windows refuses, or names that are too long, download in full.
- Downloading a course no longer switches screens when "always ask where to save" is on.

**Search and accounts**
- X search, X profile posts and TikTok search work again.
- The app no longer says you are signed out of your networks when its browser just has no open tab.
- Reddit search by relevance across the whole site brings results again.
- Pinterest only shows as connected when an account is open.

**Windows**
- Updating the browser extension from the app works while Chrome is open and keeps it connected.
- In portable mode the browser extension is saved in the app's own folder.
- No black window flashes or steals the keyboard any more.
- MP3 radio stations play: they used to stay silent or stop.
- A long folder path no longer cuts the file name short.
- The cleaner's Privacy screen opens again, the mouse wheel scrolls the app list, and Refresh reads the PC again.
- If a program's own uninstaller fails, its files stay where they are.
- The port list shows the name of every program, and screen recording lists only the windows that are really open.
- Copying a file from the app no longer brings along what was copied before.
- A new Claude or Codex account shares the settings and skills of your main one without needing developer mode.
- The Claude Code plugin finds the Python you have installed and keeps accented text intact in memories.
- On a PC with MSYS2 installed, downloads work from the first use.
- The terminal memory limit works, and missions that deliver a folder finish checked.
- Two copies of OmniGet open at once no longer end up on the same local port.

**App**
- The app no longer closes when an agent uses the Canvas.
- An agent that waits for a finished download gets the answer right away.
- The What's new screen shows the notes of the version again.
- People still on 0.10.1 can update from inside the app again.

### Security
- Remote access is stricter about network addresses, one-time codes and synced projects.
- The app window accepts only its own scripts.
- Security fixes.

### Before installing
- Install 1.0.6 on both computers to control one from the other or to sync a project.
- If you connected an AI app to OmniGet: it now reaches your local network only at the addresses you list for that connection ("Allowed IP addresses and ports"), and saving a file from a server needs write permission.
- The Windows files are not signed yet, so SmartScreen may show a warning. Keep protection enabled and check the SHA-256 for your file on the download page. If your antivirus flags the file, do not turn it off: tell us the name of the detection and which file it was.

### Contributors
Thanks to Tan665565 for the report about .aspx links (#591), to lizehao521 for the proposed fix (#596), and to Rafael Figuereo (rafaelfiguereod-stack) for reporting security problems in private.

## 1.0.5 (2026-12-26)

See and control another PC on your network, let your AI work on it, and keep a project the same on both computers. This version also fixes the black window some people got in 1.0.4, brings back the sound of videos saved without it, and no longer uses hidden PowerShell scripts to control windows and read the clipboard, the most likely reason for the antivirus alerts on Windows.

### New
- **Control another PC**: open the same screen on two computers of your network, click Control and allow it on the other one. You get its screen, sound, mouse and keyboard. The two computers talk directly, with no account, no server in the middle and no time limit.
- **In the session**: every monitor, picture quality, the resolution of the other screen, full screen, shortcuts, chat, drawing on the other screen, recording, saved pictures, switching sides, and more than one computer at a time.
- **Files between computers**: two folders side by side, copy and paste of text, images and files from one to the other, and printing here a file that is there.
- **When nobody is there**: get in with a password and a code from your phone, or always allow your own computers. Turn the other one on, lock it, restart it or turn it off from here.
- **Privacy**: turn the other screen black or block its mouse and keyboard while you work. The owner sees everything that is done and stops it with one click.
- **Full control (Windows)**: choose which of your own computers can also reach the lock screen, administrator prompts and Ctrl+Alt+Del of this one, even after a restart and with nobody here. It installs a small service that you can remove at any time.
- **Your AI on the other PC**: ask Claude Code, Codex or the model you connected to check, install or fix something there. It looks at the screen, clicks, types and runs commands there, and can ask you before each action. While it works on the other PC it runs no commands on this one, and it always asks before copying a file between them.
- **Projects**: keep the same folder on both computers. Only what changed is copied, Git branches and commits go along, a file changed on both sides waits for your choice, and whatever was replaced stays saved for 30 days.
- **Ports**: open here a site or server that is running on the other computer.
- Agents connected through MCP can copy files to and from your other computers and sync a project, besides running commands and using the desktop.
- Option to keep the .info.json next to the video.
- If OmniGet crashes while opening, a window shows where the log is so you can send it. On Windows it also says when another copy is open but stuck.
- Instagram stories and highlights can be downloaded with your own account connected.
- When you control a Mac on macOS 13 or newer, you can hear its sound.

### Improved
- Clip times, scheduled hours, torrent files and playlist items you had chosen come back after a restart. (#563)
- The keyboard focus stays where you were during setup, downloads and connections, and each button says what it acts on. (#565)
- OmniGet uses exactly the FFmpeg you chose in Settings and says so when it is missing. (#561)
- When a download started by an agent cannot run isolated, the message explains why and what to do. (#555, #562)
- With “Downloads only” on, the menu has a button to show the tools.
- When your copy of OmniGet does not include the extension, the screen offers the right ZIP.
- Courses say which protected lessons were left out, and a fully protected course no longer ends as done.
- “Search all” in Read shows which sources did not answer and why.
- Course sites without a ready helper say so and open the manual way.
- When Windows 11 blocks FFmpeg or yt-dlp, the app explains why and what still works.
- The installer stops with a message on 32-bit Windows, before copying any file.
- Canvas: return points per turn can be turned off for each workspace, and a missing cost shows as "not reported".
- Project sync: scripts that come back from Windows stay executable, and empty folders are listed among what was not copied.
- The helper that asks for administrator rights on Windows now shows the OmniGet name, version and icon.
- Streamed course lessons save the subtitle in your chosen language next to the video when subtitles are on; on Udemy, a lesson without that language says which ones it has.
- When an Instagram, YouTube or TikTok link needs a login, the app shows how to sign in step by step, starting with the built-in browser.
- When an outdated extension tries to connect, the app says it needs an update and shows how.

### Fixed
- The window no longer opens black after an update when an old shortcut was pinned. (#553, #555)
- **Auto** no longer saves a silent video when the site only offers the sound together with the picture. A download whose sound could not be joined is now reported. (#561, #563)
- **Courses:** every module is reachable in long lists, protected lessons are skipped, and the right login is used. (#546, #555)
- **Windows:** window control, the clipboard, open ports and system details no longer go through hidden PowerShell scripts, the most likely reason for the antivirus alerts of 1.0.3 and 1.0.4.
- **Windows:** FFmpeg installs again. The old address returned a web page, and a version check that hung no longer holds the installation. (#562)
- **Windows:** commands with quotes reach a paired computer as they were written, and the ports of a project are found in Windows of any language.
- **macOS:** downloads started by an agent work without Xcode installed. (#562)
- **macOS:** the window no longer freezes on a Paste menu when the clipboard holds a picture.
- **macOS:** the first installation of yt-dlp no longer fails when two parts of the app ask for it at once, and the warning about it goes away once it is installed.
- **Linux:** the AppImage shows the right name and opens in Wayland sessions that have no X display. (#547, #555, #564)
- **Instagram:** profile links, embedded posts and shared reels are recognized, and the account you pick is the one used. (#561, #564)
- Stop times are respected, canceling a torrent leaves shared files alone, and Bilibili playlists resume where they were. (#563)
- YouTube downloads that failed with error 403 while an account was connected now try a single connection, then without the account.
- “Update and retry” now really updates yt-dlp, and offers the nightly build when the stable one is already the newest.
- A folder without permission is no longer reported as a missing yt-dlp.
- Importing a second account for the same site asks whether to keep both or replace the first, and you can choose the default one.
- Instagram links that need a login use your default saved account, including links sent from the extension or the phone.
- A torrent paused right at the start stays paused.
- Leftover YouTube video and audio parts are removed even if another program had them open.
- “Audio only” on X, Reddit and direct links saves just the sound, and says so when a video has none. The same goes for the command line, the server's web page and downloads your agents ask for.
- “Most compatible” now also applies to links sent from the phone, to .webm lessons and to streams sent by the extension.
- Profile sync says when it stopped early and fetches what is missing next time.
- Lessons hosted on YouTube or Vimeo keep their name and the course folder.
- When yt-dlp or FFmpeg cannot be installed, the message shows two ways out: a proxy or a file from your computer. Two mirror fields that did nothing are gone.
- When only ffprobe is missing, the message says so.
- The torrent file list appears again when the saved network file is broken.
- Playlists mark what your imported yt-dlp history already has.
- TikTok: “Audio only” on a photo post saves just the sound.
- The notifications panel fits in small windows and in right-to-left languages.
- Updating the extension swaps its files in one step and shows the two steps left: reload and pair.
- Helper programs no longer flash a black window on Windows.
- The pairing text uses the exact name of the button in the extension.
- Connection errors say the cause: proxy, certificate, address or refusal. “Try again” is still there when you come back to the page.
- Downloading from the Global Downloader no longer switches screens.
- The extension sends a single item when video and audio live in separate folders.
- Hotmart attachments are fetched even when the first answer comes back empty.
- Retired AI models are replaced by their successor, with a note. Claude Code, Codex and Gemini CLI opened by the app use your proxy.
- Improved how redirected downloads are handled.
- The new AppImage no longer forces X11.
- On Mac, clicking the Dock icon brings the window back.
- Downloads split into several connections could be saved with a misplaced part when the server was slow to answer.
- Importing the login of another browser that brings nothing back now says so and keeps the profile you had.
- Instagram carousels in "Audio only" save the sound of the videos and say so when there are only photos.
- A lesson keeps its name when the app restarts during the download.
- Douyin: when the best quality is refused, the app tries the next one and says so in the log.
- If OmniGet closes unexpectedly during remote access, the screen's original resolution comes back when the app opens again.
- Hotmart courses hosted outside Hotmart Club now show up in the list with the reason and what to do, instead of disappearing.
- **Windows:** course names the system refuses are adjusted, very long ones are shortened to fit, and the message names the folder that refused the file.

### Security
- Ending or pausing remote access, or taking a permission away, also stops the commands, copies, open ports and syncs already running. A pause stays on after a restart.
- Whoever controls this computer from another one cannot use its mouse and keyboard to give themselves more access.
- Full control only opens for the computers you chose, checked by the code of each one. Your AI never uses it.
- The code that pairs two computers only travels encrypted, and a paired computer cannot take the name of another.
- An agent can only call a reviewed list of app commands, and cannot use them to write files where you did not allow it. (#555)
- Only the browser extension you approved can use the pairing, and a login is never sent along when a download is redirected to another site. (#555)
- **macOS:** the name of a downloaded file can no longer be read as a command when the file goes to the clipboard.
- An agent can only spend your ScrapeCreators credits when you gave it the Research permission.
- Fixed how downloaded files are opened on Windows.
- Improved folder permissions for agents.
- Improved how saved pages open.
- The app window has one more layer of protection.
- Updated the libraries named in four security notices. (#560)
- Access to another computer is stricter when connecting, when forgetting a computer and when receiving files.

## 1.0.4 (2026-12-13)

Faster multi-connection downloads, a redesigned browser extension, five full-system themes, and a smoother Courses workflow, paired with full keyboard access, Persian RTL support, and signed Windows FFmpeg recovery.

### New
- Switch across five full-system themes (Dark, Light, Midnight, Solarized, and Tonho) on every screen and dialog. (#537)
- Navigate faster with a redesigned shell, universal Quick Search, explicit Superpowers naming, a streamlined 3-step onboarding flow, and refreshed Loop mascot appearances. (#537)
- Open Courses directly from Home with bundled helpers ready out of the box, Udemy fixes, and a new i9 Educação helper. (#504, #537)
- Download direct files faster with multi-connection HTTP range segmentation, live pause and resume, dynamic bandwidth caps, and smart retry backoff. (#537)
- Pair the Browser Extension v2 in one click with a 3-tab popup, live video/audio/HLS/DASH and subtitle sniffing, optional download takeover, and automatic session cookie handoff. (#537)
- Connect Hermes from Settings without putting your access token in the command. (#537)
- Reach menus, media controls, attachments, note stacks, simulator controls, and Command Palette focus containment with the keyboard. (#446)
- Follow a batch from the command line with a queue ID for each accepted item. Wait for every item and keep earlier receipts if one request fails. (#537)

### Improved
- Read the sidebar, queue, and settings from right to left in Persian. Paths, URLs, and progress keep their original direction. (#447)
- Use an installed copy of FFmpeg or yt-dlp by entering its full path. OmniGet checks the selected executable and looks for ffprobe beside FFmpeg. (#537)
- Check for supported AppImage updates with the embedded update information and matching delta index. (#533)
- Migrated font reading to `skrifa` and updated RustCrypto and workspace dependencies across desktop and mobile. (#451, #489, #527)

### Fixed
- Install a verified signed Shutter Encoder FFmpeg bundle on Windows and serialize concurrent setup calls so simultaneous downloads reuse the completed install. (#468, #532)
- Keep playlist exclusions and include all selected carousel items. Extract audio from a combined stream and honor the configured audio format whenever Audio Only is selected. (#503)
- Keep the original download if FFmpeg cannot add optional metadata. Use the selected account when syncing profiles. (#537)
- Preserve MSI installations during updates and offer a manual download when the installation type is unclear. (#505)
- Let you retry when the Windows app list stalls and stop waiting on system checks that do not respond. (#537)
- Use a dedicated Windows thread for Recycle Bin operations. Recover from missing download tools during setup. (#537)
- Restore focus after closing Canvas dialogs and open the backup list without interrupting the workspace. (#446)
- Migrate retired Anthropic defaults while keeping custom model choices. (#529)

### Security
- Verify updater signatures against the app's public key before assembling a release. (#528)
- Check local permissions before processing requests, limit batch sizes, and restrict automatic file checks to public addresses while keeping configured private AI endpoints working. (#537)
- Trojan proxy connections now require a valid server certificate. If a saved proxy stops connecting, check its server name and certificate. (#537)
- KOReader asks for your password again if you change the sync server or username. Use HTTPS for public sync servers. (#537)

## 1.0.3 (2026-12-02)

OmniGet 1.0.3 is a downloads release. Every download has a details panel with its segments, a checksum check and a way to replace an expired link without losing what is already saved, the list can be searched, sorted and cleared in bulk, and a bell keeps finished downloads and errors in one place. You choose what happens when a file already exists, keep the server's modified date, limit the speed, save header presets and use them in rules, and stop seeding a torrent at a ratio or after a time. Links to GitHub releases, Hugging Face models and datasets, arXiv papers and FTP servers download directly, with optional mirrors for GitHub and Hugging Face, and a ZIP on a server can be opened to take only the files you pick.

An Aria2 JSON-RPC server, off by default and bound to this computer, takes tasks from AriaNg and scripts. The omniget command installs to your PATH from Settings and gains doctor, queue, schema, serve and tube commands. Gallery joins the superpowers as one library for finished downloads, saved pages and cloned sites, and Branding keeps brand kits with colors, type, logo and voice. The browser extension shows a download button over media, can take over the browser's downloads and saves a page or a whole site to the Gallery. Two computers on the same network can pair over pinned TLS so an agent on one can use the other. The first run asks whether to connect a coding agent or just download, and store helpers update themselves when used. A Phone app section in Settings, off by default, lets a paired phone on the same Wi-Fi send links to this computer, follow downloads and save files from the library, paired by QR code or a 6-digit code over pinned TLS. Agents can send an image or any other file to a phone chat, with an optional caption.

Fixes: the local bridge no longer registers the same route twice, and the Read directory login is dropped by clearing it.

## 1.0.2 (2026-11-27)

OmniGet 1.0.2 lets you choose the audio language of a download and gives a compatible H.264 MP4 from every download engine, direct downloads included. A proxy pool serves downloads, Scrape and the HTTP tool, a Downloads only switch hides Tools and the Canvas, and Quick tools in the menu bar or tray paste a link to download, keep the computer awake, show CPU, memory, disk and network, set the volume per app and keep a clipboard history in memory only. Phone Chats can reply, react, send files, tag chats and answer by itself with your rules, the Canvas gains return points before every agent turn, a list of agents waiting for you, a spending limit meter and a lead terminal, and About & community shows the roadmap and takes ideas.

Fixes: download progress no longer freezes or shows half on single-file downloads, a finished download is no longer failed when ffprobe is missing, background removal works on fresh installs by fetching ONNX Runtime from getomniget.com, and a 404 or 5xx from a server is no longer blamed on the connection. On Windows, agents can queue downloads again, online radio no longer goes silent after two seconds, Wash My Belly starts winget and lists programs right away, and FFmpeg updates swap ffmpeg and ffprobe together. On Linux, .deb and .rpm installs point to the download page instead of a self-update that never ends. History keeps 10,000 downloads, Russian is complete, the Help section is gone and dependencies with security advisories are updated.

## 1.0.1 (2026-11-11)

OmniGet 1.0.1 adds new superpowers: clients for Phone Chats, Server Chats, Short Posts, Photo Feed and Clip Feed, where Short Posts, Photo Feed and Clip Feed run through your own session and your agents can use them over MCP with each action approved by you; a PDF editor, a photo gallery with duplicate finding, background removal, a karaoke vocal remover, and a Converter that now handles HEIC, JPEG XL, PSD layers, RAW and DXF/DWG. Design tools join them: Palette, Type, Icons, Motion, an Excalidraw board, shadcn components, screen capture, Studio for subtitles and reframing, and voice dictation. The Global Downloader gains a connector market.

Short Posts, Photo Feed and Clip Feed gain Audience, Analytics and Monitor tabs: who does not follow you back, who followed and who left, post analytics with best times, and keyword monitors; Short Posts can schedule posts while the app is open. Forums, Pin Boards and Code Hub join as new clients, Research reaches public social data with your own ScrapeCreators key, and developer tools arrive: Pack, Scrape, API, DevTools and an FTP and SFTP client.

Settings are simpler and the in-app AI chat is gone, while agents keep running on the Canvas, from the command line and over MCP. Fixes: a failed playlist is reported as an error, the playlist quality picker is no longer capped at 1080p, going back to the managed yt-dlp keeps your own file, torrents show peers and speed before the size is known, leftover downloads are remembered after a restart, and the browser extension installs to the right place in the Flatpak.

## 1.0.0 (2026-10-17)

OmniGet 1.0 adds a set of superpowers next to the downloader: a Global Downloader with a built-in browser that lists and saves the videos, audio, subtitles and documents a page loads, a YouTube client, a reader for books, comics and PDFs, a player for movies, shows and live TV, a music app, Telegram downloads and a system cleanup tool. The World becomes a canvas where agent terminals, browser portals, notes and files sit side by side, with notes you can edit from your phone.

Agents gain companies with budgets and approvals, jobs in their own git worktree with hunk-by-hunk review, Codex support and a memory that learns from each turn. Settings are redesigned with search, and updates are now served from getomniget.com, so copies on 0.10 need to install 1.0.0 once by hand.

## 0.10.1 (2026-09-21)

Help is a new section with searchable product guides that work offline, a guided connection setup for a chat subscription, an API key or a local model, and an assistant that answers from the bundled documentation. The assistant can plan an agent, check a connection and enqueue a download after you allow the step; download results are redacted so paths and secrets stay out of the chat. Each Agents surface gains a short guide for what the page does, a usage monitor for quotas and running work, and Settings can switch workspace colour presets and light or dark mode without leaving the app.

The Agents workspace is clearer about first steps: empty states point to Connect my AI, jobs and loops filter by what needs attention, the model picker lists what a provider actually returned, and a roster save that fails shows the error instead of a success toast. Seven help tools join the shared tool table and the built-in MCP server so an external agent can search the same guides.

## 0.10.0 (2026-09-19)

OmniGet gains the system that goes around an AI agent. In the new LLM section you pick an agent, attach a folder and ask for a change: the agent reads, edits, applies patches and runs commands inside that folder only, asks before anything that writes and shows the command or the diff, and one click undoes a whole turn from a shadow git that never touches your repository. "Always" remembers a kind of command, such as git status, instead of a whole line. Jobs outlive the window, Loops repeat rounds until a check command passes or the rounds or minutes run out, and triggers start a job from a cron line or a webhook on the local bridge; the command line drives the same queue with omniget agent run, loop and jobs. Claude Code and Codex accounts plug in with their quota on screen, any CLI that speaks the Agent Client Protocol joins the roster as an agent, agents share a project knowledge base of markdown notes, and skills install from owner/repo after a scan. Models come from a local server or your own keys, with a router that falls back when a quota runs out.

The World is a house where your agents live: it is made on your first visit, the agents of your roster move in, follow a routine, walk to the workbench when a tool runs, and their energy is their quota. Open the house to get a code and a friend can walk in, see your agents and chat; your app stays the authority and the room server only relays, with a hello signed by your local profile instead of an account. The room server is a single binary you can host yourself. A floating Omni pet reacts to what the agents do, including Claude Code or Codex running in a terminal, and answers permission prompts. An optional limits strip on a screen edge shows one ring per coding assistant with how much of each usage limit is gone and when it resets; it is off by default and reads only the login each tool already keeps on your machine. The experimental OmniDisc chat was retired to make room for this. The agent shell is sandboxed on macOS only.

## 0.9.2 (2026-09-11)

Tools grows from 108 to 156, with eight new categories: Audio, CTF, Twitch, Music, Reddit, Bilibili, Games and LinkedIn. Video tools compress to a target size in two passes, make GIFs and WebPs, cut out silences, convert, burn and resync subtitles, take out flicker, grain and banding, stabilize shaky footage and turn a clip into a WhatsApp or Telegram sticker that fits the size limit. Audio tools normalize loudness to EBU R128 and remove background noise. PDF tools repair broken files, add a password, a watermark or page numbers, crop margins, build a bookmark outline, export clean Markdown and find text still sitting underneath a black redaction bar. Image tools read and strip EXIF and GPS, build favicon and app icon packs, compress in batches, find near-duplicates, slice and pack spritesheets and stitch scrolled screenshots. Files gains a secure shred, System an ad and telemetry hosts blocker, and CTF brings hashes, magic bytes and entropy, classical ciphers, XOR brute force, encodings and frequency analysis.

Twitch saves a channel's emotes and badges from BTTV, FFZ and 7TV and exports chat replays. Reddit downloads v.redd.it videos with sound and galleries, archives a thread with every comment and reads your data export. Music mirrors a playlist onto your local library, fetches synced lyrics from LRCLIB and opens your full Spotify history. LinkedIn reads your data export offline: connections, messages, a profile score and what advertisers know about you. Games checks ProtonDB tiers for your Steam library and sorts Switch, Game Bar, ShadowPlay, OBS and Steam captures by game. Bilibili exports danmaku without downloading the video and burns it onto a clip. The browser extension finds playlists a player builds in JavaScript that never cross the network, estimates HLS sizes, pairs a video track with its audio, rejects HTML error pages served as media, sends only the headers a download needs, lets you edit its capture rules and can back up the list of your installed extensions. Fixes: a batch of queued downloads could lose items because they shared an id, Bilibili collection links in the current format were not recognized, the extension installer reported success when it copied nothing, and AppImages now install through Gear Lever.

## 0.9.1 (2026-09-05)

OmniGet gains a Tools section: 108 single-purpose tools in 16 categories, each an isolated command with a tile in the app and an entry on the built-in MCP server, so an AI agent can drive them too. Instagram gets 24 tools over your own session (stories without marking them seen, highlights, who does not follow back, ghost followers, analytics, giveaway picker, publishing), X gets 10 (thread unroll, post to image, profile media, bookmarks, your archive, Grok), Pinterest gets 10 (original-quality pins, board and profile backup with incremental sync, search without AI or ads, duplicates, palettes). Speech tools transcribe offline with whisper.cpp, speak with Edge voices, translate and dub subtitles. PDF tools merge, split, compress, convert, OCR and sanitize on the PDFium the app already manages. System tools clean caches, map the disk, manage startup items and uninstall leftovers, with Windows-only debloat, registry, privacy and hardening. AI tools compare model prices, track spending, manage Ollama models and an API key vault.

The interface was rebuilt with a single amber accent, a glass sidebar, colored tile icons, a new app icon and a three-step onboarding. The download engine starts yt-dlp as a zipapp on a system Python when one exists, adapts connections per site and halves them on rate limits, segments large direct files properly, stops retrying dead sources and keeps the exact command of every download so it can be edited and rerun. The Courses plugin reaches 1.1.0: Hotmart signs in through its new OIDC flow, Rocketseat validates logins properly and lists the whole catalog, Meta-Analysis Academy is a new platform, and sections can be chosen before downloading. The browser extension groups cookies by real site so Brazilian domains no longer share one bucket, adds Rocketseat and a Force H.264 switch. The League of Legends companion is on by default and gains a profile editor, skin and ward roulette, champion and lane raffles, full match history through the client gateway and an AI coach, all marked beta. Two fixes: the interface could show no text when a translation failed to load, and Settings could spin forever after a failed settings load.

## 0.9.0 (2026-08-29)

Chat ships turned on, already connected, with voice, video and screen sharing built in. Screen sharing now reaches viewers: streams are discovered from the media layer rather than from a status message that could go missing, and the person sharing sees a preview of their own screen. Calls and screen sharing work on Linux through the desktop's screen-sharing portal on both X11 and Wayland, using VAAPI or NVENC where the machine has them. The macOS microphone works again — the app now asks for the permission macOS requires, where before the system quietly handed it an empty microphone. Files sent through chat are deleted from the server after thirty minutes and are encrypted at rest until then, so what the server no longer holds cannot leak later; each attachment shows how long it has left. If the disk fills, everyone is warned while there is still room. Animations and the share preview stop while the window is in the background, so a chat behind a game costs as little as possible.

## 0.8.9 (2026-08-28)

Menus in the chat opened where nothing could see them, so the buttons that opened them looked broken. The server rail hides horizontal overflow because it scrolls, and its plus menu was placed outside the rail's width, so clicking it opened a menu the browser then erased. The message list was worse: every row is layout-contained for scrolling performance, which anchors even a fixed-position element to that one row, so the message menu and the reaction picker were cut off for anything in the lower half of the conversation and the image viewer opened as a sliver instead of filling the window. Menus are now measured from the button that opens them and drawn outside the list, flipping above when they would fall off the bottom, and they close when you click away, press Escape, resize or scroll.

## 0.8.8 (2026-08-28)

OmniGet gains a chat of its own. Turn on "Chat (OmniDisc)" in Settings and the app connects to a server you host yourself for text, voice, screen sharing and file transfer with the people you choose, without a third party in the middle. Direct messages and the files sent in them are end-to-end encrypted with MLS, and the key for an encrypted call is derived from that same group rather than handed out by the server, so the operator of an instance cannot listen in. Voice runs entirely in Rust instead of the web view, which keeps a call under five percent of one core; screen sharing on macOS captures with ScreenCaptureKit and encodes with the machine's own VideoToolbox, so 1440p at 120 frames a second is hardware work rather than processor work, and per-application audio lets you share a game's sound without sharing everything else. Windows gets the same set: capture goes through Windows.Graphics.Capture, application and system audio through WASAPI process loopback, and encoding prefers whatever hardware H.264 encoder the machine has — Intel, AMD or NVIDIA — falling back to software when there is none. The feature is off by default and is new, so treat it as such; on Linux the calls, files and text work while screen capture is still to come. Separately, the banner that appears when yt-dlp is missing used to display the names of its own translation strings instead of a sentence, because those strings existed in no language at all. Traditional Chinese shipped as a language but appeared in neither language menu, and Russian was missing from the one shown during setup; both are now offered wherever the others are. Windows builds link the C runtime statically and no longer require the Visual C++ redistributable, and the Debian package now declares the audio library it needs instead of failing at first launch. Two fixes to how the app keeps its secrets. On a development build the keychain prompt used to return on every launch no matter how many times it was answered, because macOS ties the permission to the exact binary and a development build is rebuilt unsigned every time; those builds now use the encrypted file store, and only signed releases touch the keychain. Secrets are also read once per launch instead of once per reconnection.

## 0.8.6 (2026-08-18)

Opening Settings could bring the machine to its knees. Each dependency row ran an effect that read its own loading flag and then wrote it, so every finished round trip scheduled the next one — and the archived-versions lookup behind it called the routine that downloads yt-dlp and starts a freshness check and a JS-runtime check, spawning a yt-dlp and a deno process every pass. Locating a binary no longer starts anything. Cancelled downloads stay cancelled: a removed item could be recreated by a progress event still in flight, finish its bar and sit in the list refusing to be removed. Six command palette entries showed raw translation keys because the keys existed nowhere; they now reuse the sidebar's own names, and the three entries that duplicated navigation exactly were removed in favour of the paste action that was translated in every language and never wired up. Bilibili collection links of the channel/collectiondetail form downloaded the uploader's entire channel instead of the collection. Instagram Reels whose metadata exposes only a cover image are downloaded as video instead of being saved as a JPG and reported as a successful video. On macOS the browser-login window now reads the WebView's own cookie store, so HttpOnly session cookies are captured instead of silently missing — the reason a visibly logged-in Hotmart session still reported itself as unauthenticated. A custom PDFium is reported as installed and is actually loaded by the reader, instead of being recorded, displayed and ignored. The batch download mode selector is back for multiple URLs. And building from source no longer needs the release signing key.

## 0.8.5 (2026-07-31)

The League page now shows loading skeletons instead of pretending to be empty: the match history no longer says "no matches" while it is still fetching, and the profile, match details, win analysis and scouting draw placeholder shapes that respect the reduced-motion preference. Behind it, talking to the League client got cheaper — one shared HTTP client instead of building a new one per request, no extra liveness probe when the push connection already proves the client is alive, and on Windows the expensive process query only runs after a cheap check confirms the client is actually running. The Telegram section speaks all eleven languages again: an earlier change had left a duplicate block in the translation files that silently swallowed sixty-five strings, and the original translations were restored from history rather than replaced with English. Portable mode on macOS now says plainly in settings that the WebView keeps its session data under the user profile and cannot be redirected — being honest about the limitation instead of erasing data to hide it. And the mascot panel's square corners no longer poke past the rounded corners of the home card.

## 0.8.4 (2026-07-31)

Two fixes. Hotmart's browser login could report success while you were still sitting on the login page: the success check matched the target hostname as a substring of the visited host and path, and DoubleClick's ad tracker embeds the login redirect target inside its path as matrix parameters, unencoded — so a tracking request fired the success signal, the app started a 30-second wait for a session cookie that could not exist yet, and the login ended with zero cookies. The pattern now has to match the real hostname, exactly or as a subdomain, with an optional path prefix. And when Windows refuses to load a plugin, the error now carries the operating system's reason — a missing dependency, a blocked or corrupted file — instead of the bare "LoadLibraryExW failed" that gave nothing to act on.

## 0.8.3 (2026-07-30)

Second pass at the freeze that could lock the window while the League page was open. The page mounts all eight panels at once and keeps them mounted so that switching tabs never loses your place, but that also meant every state change made all eight re-evaluate and redraw — and the same thread draws the app navigation, so saturating it froze everything, including the menu. An inactive panel now keeps its instance, state and effects while rendering nothing: auto runes still applies from any tab, spell timers survive, and the drawing cost drops to a single panel. The live tab was also being mounted twice, each copy running its own timers. On the backend, lobby and ready check updates are now coalesced the same way champion select already was — the lobby republishes on every queue estimate tick and the ready check on every countdown tick — client messages are filtered by resource before being parsed instead of after, since the subscription receives events from every plugin the client runs, and settings are cached briefly instead of being read from disk on every event. Looking up the client no longer holds its lock across a network round trip, which had put every League command in a single queue behind one request.

## 0.8.2 (2026-07-30)

Fixes the freeze that could lock the whole window while the League page was open. The client republishes its champion select session several times per second — the phase clock alone changes on every tick — and each of those updates was pushed to the interface, forcing every mounted panel to redraw until the app stopped responding to clicks, including the menu. The session is now only sent when something the interface reads actually changed, with a heartbeat so it never goes stale, and the in-game pollers drop a tick that arrives while the previous one is still running instead of queueing another round of requests. Match history gains what it was missing: runes and summoner spells for every player, all seven item slots, and the full stat line — damage dealt, taken and mitigated, healing, objective damage, gold and CS per minute, vision score, wards placed, killed and control, crowd control time, best killing spree, multikills, first blood and first tower. Clicking any name on the scoreboard opens that player's recent matches.

## 0.8.1 (2026-07-30)

League of Legends support is now built into OmniGet instead of being a plugin. Champ select gains an auto accept with a delay you choose, an auto pick that can declare only or lock at the last second, a ban guard that will not take a champion an ally already called, and an ARAM reroll that keeps the champion you already have. Lobbies are read before the game starts: premades are grouped by the party id the game itself reports, players you have noted before are flagged, five-stacks with hidden profiles are called out, and player ratings wait for a minimum number of games before judging. In game there are objective timers with an estimate of what each is worth, a build reference with ability order and items by phase, a match-found notification for when the window is not focused, and a way to restart the client interface without losing the queue. On the download side: rules send links from a given channel straight to a folder in a chosen quality, evaluated at enqueue and never overriding a choice made in the session; yt-dlp, FFmpeg and PDFium can point at a binary anywhere and it is referenced in place rather than copied, so updating your own copy takes effect immediately; Threads posts, images and carousels download through a native extractor, since yt-dlp has none; the same file in two places stops occupying space twice; a re-edited or re-uploaded video is reported before it overwrites the old one; and the download queue is now an append-only log flushed per record, so a crash can damage at most the last entry instead of the whole queue. Fixes: the keyboard shortcut now shows Ctrl on Windows and Linux instead of the macOS key, which does not exist there; the title bar no longer reserves macOS window-control space on other platforms nor places its own buttons where Windows and Linux draw close; the command-line binary build was repaired and ships again. Portable mode remains uncovered on macOS, where the WebView cannot be redirected, and the app now says so.

## 0.8.0 (2026-07-29)

Six features that shipped as tested-but-unreachable code are now wired to the app: the root cause panel translates a failed download into a cause and one action; yt-dlp retries with browser impersonation when a site blocks by TLS fingerprint, and uses a PO token provider when one is configured and answering; a yt-dlp update now archives the previous binary so it can be rolled back from the dependencies table; segment concurrency is measured per host and the configured number becomes a ceiling instead of a fixed value; a redacted trace of the last download lines is included in the diagnostic report; and batch downloads are checked before queueing, skipping unsupported and repeated links instead of failing them one by one. Portable mode no longer leaves a folder in the user profile on Linux, which was the same bug as the Windows one and had gone unnoticed. The browser extension section of settings was never translated and showed Portuguese in every language; the dependency row menu was clipped by the table and its options could not be reached. Continuous integration now launches the app on Windows and Linux and fails if the window does not open. Accessibility preferences for reduced motion and transparency were added. The omniget-cli binary now ships with releases, and a WebView2 fixed runtime placed beside the executable is detected and used.

## 0.7.7 (2026-07-28)

Security release. Fragmented manifests (HLS/DASH) are no longer handed to aria2c, closing the arbitrary code execution vector of CVE-2026-50574; the external downloader is now scoped to plain http and ftp. TLS certificate verification is enabled by default for every download, metadata fetch and search, with an opt-out for networks that intercept TLS. Every managed binary (yt-dlp, FFmpeg, Deno, gallery-dl, aria2c) is verified against a published SHA-256 and refused on mismatch. The YouTube rate-limit throttle now actually applies, after two conflicting flags were being sent. Corrupted settings, cookie and plugin state files are quarantined instead of being silently replaced and overwritten. Settings now flag a yt-dlp older than 2026.06.09 as outdated. Fixes the global download hotkey failing silently, the macOS window not being draggable, and the macOS hotkey recorder never capturing keys. Batch downloads can now pick audio-only or no-sound mode.

## 0.7.6 (2026-07-28)

League of Legends menu gains trade auto-response, champion select greeting, deep analysis tags, a match scoreboard, summoner spell timers and encounter tracking. Live client updates now arrive over a websocket with response caching, and spectate and dodge actions were added.

## 0.7.5 (2026-07-28)

Fixes reachable League profiles being mislabelled as private, and enables the opt-in League menu by default in settings.

## 0.7.4 (2026-07-28)

League of Legends menu gains item builds derived from local match history, a Meta tab with client-recommended runes and champion tiers, player search, best duos, jungle pathing and chat summary, plus a statistical match model with live economy and configurable role goals.

## 0.7.3 (2026-07-28)

New opt-in League of Legends menu, off by default, with lobby and champion select tools, ARAM bench, live game panel and match scouting. Fixes the schedule date and time fields, scrolling in the downloads list, the scope of clear-finished, native direct media downloads and the portable WebView2 directory. The configured proxy is honoured when the host is empty, proxy settings save reliably, and DRM merge errors are reported properly.

## 0.7.2 (2026-07-10)

Plugins built against an incompatible ABI or toolchain are now rejected with a clear error instead of segfaulting the app. The settings store is anchored to the portable data directory and plugin caches stay in the app data directory in portable mode. The asset protocol now works on paths containing dot components such as ~/.local on Linux. Browser extension pairing gained a feedback loop and a stale-token deadlock was fixed. New Russian locale for the browser extension.

## 0.7.0 (2026-06-14)

Plugins install and update themselves at runtime with no restart, using defaults from the registry and honouring uninstalls. Redesigned marketplace with a My Plugins view and live install state. Settings were restructured into a grouped sidebar with drill-down sections, a search that filters and highlights, and controls removed for fields the backend ignored. New macOS shell with a source-list sidebar and command palette. The home omnibox was rebuilt around a URL bar, inspector and hero.

## 0.6.4 (2026-06-11)

Plain file URLs (zip, rar, exe, pdf and more) now download natively through the segmented HTTP engine with resume, skipping yt-dlp and the quality picker. Quality tags only appear on actual video files. Douyin share links are resolved and canonicalized. Subtitle language is probed from the video before download, the keep-VTT option works and subtitle files always land next to the video. Downloads that produce no file are reported as failures instead of fake successes. The dependency updater really updates yt-dlp and FFmpeg now, with safe in-place replacement on Windows. The configured proxy applies to every connection (marketplace, plugin installs, bilibili, HLS, app updater) and the plugin registry falls back to jsDelivr on restricted networks. Bilibili premium playback, watch-later and history import work with cookies imported through the cookie manager. Cookies can be selected and deleted in bulk. The study reader gains Ctrl+wheel zoom for every format and permanent ebook deletion, and the music player progress bar is always visible with keyboard seeking. New Russian translation.

## 0.6.3 (2026-05-18)

Real download speed and ETA read straight from the downloader instead of estimated from a percentage, so they stay correct even when the file size is unknown, plus a stall watchdog and ETA cleared on pause. Live streams now report real downloaded size and speed. New image gallery downloader (DeviantArt, Pixiv, ArtStation, Flickr, Tumblr, Imgur albums, Kemono, Newgrounds and image boards). Channel Follow uses lighter incremental polling on YouTube. Download history and followed channels moved to a local SQLite database with a one-time import of the old data. Subtitle Workshop now opens and saves ASS, adds one-click auto-fix, two-point sync and AI grammar fix. yt-dlp is verified by SHA256 before it runs and can track the nightly channel.

## 0.6.2 (2026-05-18)

Torrent file selection before download, automatic public trackers and UPnP port mapping, and a tray download-speed readout. New Channel Follow: subscribe to a channel or playlist and auto-download new uploads in the background with notifications. New AI features (bring your own OpenAI, Anthropic or local key, never logged): video summaries, Whisper transcription fallback, and an AI/preset video-tools panel gated by an ffmpeg safety allowlist. New Subtitle Workshop editor with waveform and scene markers. Download scheduling with optional auto-stop, and the system stays awake while downloads run. Localization fixes across the marketplace and settings.

## 0.6.1 (2026-05-12)

YouTube playlist quality settings now respected. Per-video format picker hidden for playlists. Aria2c progress correctly reported in the queue (was stuck at 0% until completion). Quality chip shown on each queue item to confirm what's being downloaded.

## 0.5.2 (2026-05-06)

Bruno

## 0.5.1 (2026-05-05)

Plugin loading: surface ABI-mismatch errors with a "reinstall" prompt instead of an endless "restart" loop (fixes #102), and show the underlying load error on the Marketplace card. i18n: replace hardcoded Portuguese strings in the study command palette with translated keys across all 8 locales.

## 0.5.0 (2026-05-03)

Visual restructure: refreshed theme grid, reorganized settings, mascot celebrations with new "amazed" state, and gamified pets. Accessibility: aria-live regions on toasts. Reliability: torrent session shuts down gracefully on app exit, Pinterest regex validated at init. Tooling: single-command version bump, i18n keys auto-generated, multi-OS CI matrix.

## 0.4.2 (2026-04-14)

Bug fixes and improvements.

## 0.4.1 (2026-04-13)

Fix Instagram downloads failing with "Server returned HTML instead of media" when the primary extractors fell back to yt-dlp. The browser extension now requests wildcard host permissions only when the media sniffer is enabled, ships with an explicit allowlist for 13 supported platforms, and distinguishes the two popup toggles (open app vs. media detection) with separate icons. Native host logging redacts cookie values; cookie-domain mappings are now data-driven.

## 0.4.0 (2026-04-05)

Plugin system release: courses, telegram, and convert plugins now ship independently via Marketplace. Version 0.4.0 enables the new plugin architecture.

## 0.3.7 (2026-03-18)

35+ course platforms (Teachable, Kajabi, Skool, Pluralsight, MasterClass, Rocketseat, Estratégia, and more), Chinese platform support (Bilibili, Douyin, Xiaohongshu), P2P file transfer with iroh relay, TikTok quality fix, torrent file picker, cookie JSON import, and numerous bug fixes.

## 0.3.6 (2026-03-08)

Light theme fixes, Greek language support, ffmpeg merge fix for downloads, performance improvements, and open folder button for completed downloads.

## 0.3.4 (2026-03-01)

Fix hidden PowerShell window on clipboard copy, corrected flatpak build patches, and updated Linux build dependencies.

## 0.3.3 (2026-03-01)

Dual-mode hotkey binding input, flatpak build fixes, and improvements.

## 0.3.2 (2026-02-27)

Bug fixes and improvements.

## 0.3.1 (2026-02-26)

Added Chinese, Japanese, Italian, and French translations. Performance improvements and error message cleanup.

## 0.3.0 (2026-02-24)

Major version bump with new features and improvements.

## 0.2.16 (2026-02-23)

Tray icon badge with active download count, dynamic window title, and mobile readiness improvements.

## 0.2.14 (2026-02-19)

Telegram improvements: thumbnail previews with LRU cache, media search, and memory cleanup on navigation.
