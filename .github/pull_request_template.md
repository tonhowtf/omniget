## What changes for the user

<!-- What someone using OmniGet gets or notices. Link the issue if there is one. -->

## How it was tested

<!-- Include the system, steps and results. For UI changes, mention keyboard focus, screen reader feedback or the language and screen you checked. Distinguish released and development builds. -->

Keep private links, personal data and credentials out of examples, logs and screenshots. Report vulnerabilities through the [private security channel](https://github.com/tonhowtf/omniget/security/policy).

## Checklist

- [ ] `pnpm verify` passes
- [ ] New feature copy starts in `src/lib/i18n/en.json`. Translation PRs use human translations and preserve placeholders. For either change, `pnpm check:i18n` passes.
- [ ] If a feature was added, changed or removed, the READMEs (all four) are updated
- [ ] Commits are signed off (`git commit -s`, see CONTRIBUTING.md)
- [ ] One subject per PR, title in [Conventional Commits](https://www.conventionalcommits.org/) form
- [ ] An AI tool wrote a meaningful part of this, and I read, ran and can explain all of it (leave unticked if no AI tool was used)

See [CONTRIBUTING.md](https://github.com/tonhowtf/omniget/blob/main/CONTRIBUTING.md) for the rules behind these.
