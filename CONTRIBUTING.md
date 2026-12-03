# Contributing to Multron Download Manager

Thank you for helping build Multron. Please read this page before you open a pull request.

## Who can contribute

Everyone. Multron Download Manager is free and open-source software under the [GNU General Public License v3.0 or later](LICENSE). Bug reports, ideas and translation suggestions go to GitHub Issues; code goes through pull requests from your fork.

## Contributor License Agreement

Before your first pull request can be merged, accept the [Contributor License Agreement](CLA.md) by ticking its box in the pull request. You keep the copyright to your work; the agreement lets the Multron Community publish it under the GPL and also under other licenses, for example in paid add-ons.

- Your contribution must be your own work, or you must have the right to send it.
- Code from other projects is fine if its license allows it to be used in GPL software and relicensed by us: MIT, Apache-2.0, BSD, ISC, Zlib and similar. Do not copy GPL, AGPL or LGPL code from other projects, because we could not relicense it. Name the source in the pull request and add new dependencies to [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

## Workflow

1. Fork the repository (members of the organization can branch here) and create a branch from `main` (`feat/...`, `fix/...`).
2. Make your change and keep it focused on one topic.
3. Run the checks:
   ```bash
   npm test
   npm run check
   ```
   `npm run check` runs clippy, svelte-check and the translation check.
4. Open a pull request against `main`. Do not push directly to `main`.

## Style

- Follow the existing code: Rust is formatted with `cargo fmt`, the UI uses Svelte 5 and Tailwind CSS v4.
- Do not add code comments; name things clearly instead.
- All UI text is written in English and wrapped in `t('…')`. Add the translation to every language file in `lang/` (`<code>.ini`, keyed by the English text) — `npm run check:i18n` lists anything missing.
- The app is English by default and follows the system language.
