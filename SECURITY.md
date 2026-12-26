# Security policy

## Supported versions

Security fixes go into the latest release. Check [GitHub releases](https://github.com/tonhowtf/omniget/releases) for the published version and [official downloads](https://getomniget.com/download) for the SHA-256 of each current installer. A change on `main` may still be awaiting release.

## Reporting a vulnerability

Use [GitHub's private reporting form](https://github.com/tonhowtf/omniget/security/advisories/new) or email [security@getomniget.com](mailto:security@getomniget.com). Keep the report out of public issues, discussions, Discord and the website chat.

Please include what you can.

- The OmniGet version, operating system and installation format.
- The affected feature, required access and impact.
- The expected result and what you observed with test data.

Remove tokens, cookies, pairing codes, private links and personal information. If you exposed a secret publicly, revoke it with the provider before sending a redacted report.

You will get an answer saying the report arrived, then a second one once it has been reproduced or ruled out. A fix ships in a normal release, and the release notes credit you unless you ask to stay anonymous.

## Scope

In scope: the desktop app, the command-line tools and the MCP server in this repository, remote access and project sync between two computers, the browser extension, the updater, and the way OmniGet downloads and verifies the tools it manages (yt-dlp, FFmpeg, gallery-dl, aria2 and others).

Out of scope: vulnerabilities in those third-party tools themselves (report them upstream; tell us too if OmniGet makes them worse), sites OmniGet downloads from, and anything that needs an attacker who already controls your user account on the machine.

## If an update fails verification

Stop the update and keep the current installation. [Check the download](https://getomniget.com/docs/install#check-the-hash) against the checksum for the exact filename and architecture. A checksum can identify a mismatched download. The built-in updater also requires a valid signature.

If a fresh copy still fails, keep system protections enabled and include the filename, version and exact warning in a private report. See [release verification](https://getomniget.com/security).
