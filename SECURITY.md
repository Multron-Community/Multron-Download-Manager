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
- the app's side of the Multron Cloud malware scan, including which information and download addresses it sends (see the [Cloud Malware Scan License Agreement](MULTRON_CLOUD_EULA.md)).

Out of scope:

- bugs in yt-dlp, FFmpeg, Deno or other third-party projects themselves: please report those to their own projects (tell us too if Multron makes them easier to exploit);
- modified or unofficial builds, and copies downloaded from sites other than the official sources listed in the README;
- attacks that need an attacker who already controls your user account or your computer;
- antivirus false positives: open a normal issue for those.

## How downloads of the app and its helper programs are checked

- **App updates:** the app installs an update only when `update.json` carries a valid Ed25519 signature made with the Multron Download Manager signing key. The public key is built into the app, the private key exists only as a GitHub secret of the release workflow, and every update file must match the SHA-256 listed in the signed `update.json`.
- **yt-dlp:** the app downloads `SHA2-256SUMS` and `SHA2-256SUMS.sig` from the same yt-dlp release and checks the signature against the yt-dlp signing key built into the app (fingerprint `AC0C BBE6 848D 6A87 3464 AF4E 57CF 6593 3B5A 7581`, the key from the yt-dlp README). yt-dlp is installed only when the signature is valid and the downloaded file matches its line in that list.
- **Deno:** the app downloads the `.sha256sum` file Deno publishes next to each release file and installs Deno only when the download matches it.
- **FFmpeg:** FFmpeg builds have no signature of their own, so a GitHub workflow checks the newest builds every day (yt-dlp/FFmpeg-Builds on Windows and Linux, evermeet.cx on macOS) and publishes a list of fixed download addresses and SHA-256 checksums signed with a separate Multron Download Manager key that is used for nothing else. The app installs FFmpeg only from an address in that list, only when the list's signature is valid and not older than one it already saw, and only when the download matches the listed checksum.
- **When a check fails**, the helper program is not installed and the download is deleted. Settings → Media → *Check helper programs before installing them* (on by default) can be turned off if a check keeps a helper program from being installed; with it off, the app falls back to the published checksums without signatures. Linux packages that use the system's yt-dlp, FFmpeg and Deno do not download them at all.

## Safe harbor

We will not take action against anyone who looks for vulnerabilities in good faith, follows this policy, does not access or change other people's data, and does not disrupt services such as Multron Cloud. Test only against your own installation and your own accounts.
