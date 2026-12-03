# Security policy

Multron Download Manager downloads files from the internet, talks to your browser and installs its own updates, so we take security reports seriously. Thank you for helping keep its users safe.

## Supported versions

Only the latest release gets security fixes. The app updates itself, and fixes are not backported to older versions.

| Version | Supported |
| --- | --- |
| Latest release | Yes |
| Older releases | No |

## Reporting a vulnerability

**Please do not report security problems in public issues, discussions or forum posts.**

Report them privately on GitHub: open the [Security tab](https://github.com/Multron-Community/Multron-Download-Manager/security) and press **Report a vulnerability**, or go straight to [the report form](https://github.com/Multron-Community/Multron-Download-Manager/security/advisories/new). Only the maintainers can see the report.

Please include:

- the app version and your operating system (and browser, if the extension is involved);
- what an attacker can do, and what they need for it (for example a malicious web page, a crafted file or a network position);
- steps to reproduce, ideally with a proof of concept;
- any idea you have for a fix.

## What happens next

- We confirm that we received the report within **7 days**.
- We look into it, keep you informed in the private report and tell you whether we accept it.
- When a fix is ready we publish a new release and a GitHub security advisory. You are credited in the advisory unless you would rather stay anonymous.
- Please give us up to **90 days** to release a fix before you publish details. If users are already being attacked, we move faster.

## Scope

In scope:

- the desktop app on Windows, macOS and Linux, including the official installers and packages;
- the browser extensions for Chrome, Edge, Firefox and other browsers;
- the local browser bridge, the native-messaging helper and the update mechanism (signed `update.json`, update downloads);
- how the app downloads, verifies, names and stores files, and how it downloads and runs its helper tools (yt-dlp, FFmpeg, Deno);
- the app's side of the Multron Cloud malware scan.

Out of scope:

- bugs in yt-dlp, FFmpeg, Deno or other third-party projects themselves: please report those to their own projects (tell us too if Multron makes them easier to exploit);
- modified or unofficial builds, and copies downloaded from sites other than the official sources listed in the README;
- attacks that need an attacker who already controls your user account or your computer;
- antivirus false positives: open a normal issue for those.

## Safe harbor

We will not take action against anyone who looks for vulnerabilities in good faith, follows this policy, does not access or change other people's data, and does not disrupt services such as Multron Cloud. Test only against your own installation and your own accounts.
