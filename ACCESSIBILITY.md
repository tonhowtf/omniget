# Accessibility

OmniGet has had no formal accessibility audit and makes no claim of WCAG conformance. A barrier that stops you from using a feature is a bug.

## Controls in OmniGet 1.0.3

- **Settings › Appearance › Reading and comfort** includes **Reduce motion** and **Reduce transparency**. OmniGet also follows the system preference for less motion.
- **Settings › Appearance › Theme** lets you choose light or dark mode.
- **Settings › General › Language** offers 12 languages. For wording or text that gets cut off, see [Review a language](SUPPORT.md#review-a-language).
- The built-in players can show subtitles supplied with a download.
- The local MCP server and `omniget-cli` provide another way to run many tasks. Setting up a connection and approving actions still require the app window.

## Known gaps and work in development

Arranging and connecting Canvas items by keyboard remains limited. Persian uses right-to-left text, but some controls may still appear on the wrong side.

Development builds after 1.0.3 add keyboard access to more Canvas menus and simulator controls ([#446](https://github.com/tonhowtf/omniget/issues/446)) and improve Persian layout in Downloads and Canvas ([#447](https://github.com/tonhowtf/omniget/issues/447)). These changes are not in 1.0.3.

## Try one task

Use your usual keyboard or screen reader, such as VoiceOver on macOS, NVDA or Narrator on Windows, or Orca on Linux. Pick one task and stop at the first barrier.

1. Go to **Settings › General › More options**. Select **Show advanced options** if needed, then **Welcome guide › Open guide**. Check where focus lands when you leave.
2. Open **Downloads**. Find a completed item and check whether you can hear its status and open its folder.
3. Change the language under **Settings › General › Language**. Check whether the selected language is announced.

## Report a barrier

Add screen reader feedback to [#448](https://github.com/tonhowtf/omniget/issues/448). For another barrier, use the [bug form](https://github.com/tonhowtf/omniget/issues/new?template=bug_report.yml). Without a GitHub account, use the [public support chat](https://getomniget.com/contact#chat).

Include four details. A text report is enough.

- Your system, OmniGet version and app language. Find the version in **About & community › About**. Identify development builds.
- Your screen reader and version, or the keyboard controls you used.
- The task, screen, last key pressed and where focus moved.
- What you heard or saw and what you expected instead.

Public reports should omit personal details, private links, paths, cookies and tokens. Send security reports privately through the [security policy](SECURITY.md).

## For contributors

- Keep `pnpm check` clean. Do not add a `svelte-ignore a11y_` comment to silence a warning on a control a person has to reach; give it a keyboard path and a name instead.
- New motion respects Reduce motion and the system setting.
- Interface text is born in `src/lib/i18n/en.json`, never hard-coded, so it can be translated and read aloud in the user's language.
- Removing one of the suppressions in [#446](https://github.com/tonhowtf/omniget/issues/446) is a good first pull request.
