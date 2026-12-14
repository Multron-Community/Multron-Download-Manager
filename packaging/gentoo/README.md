# Multron Download Manager for Gentoo

This is the Gentoo overlay of [Multron Download Manager](https://github.com/Multron-Community/Multron-Download-Manager).
It has one package, `net-misc/multron-download-manager-bin`, which installs the official
release build for amd64 and arm64 (glibc systems). It is updated automatically after every
release; please report problems in the
[main repository](https://github.com/Multron-Community/Multron-Download-Manager/issues).

## Install

```sh
emerge --ask --noreplace app-eselect/eselect-repository dev-vcs/git
eselect repository add multron git https://github.com/Multron-Community/download-manager-gentoo-overlay.git
emaint sync --repo multron
echo 'net-misc/multron-download-manager-bin ~amd64 ~arm64' >> /etc/portage/package.accept_keywords/multron
emerge --ask net-misc/multron-download-manager-bin
```

`emerge --sync` (or `emaint sync --repo multron`) followed by `emerge --update` brings new
versions; the app leaves its own updates to Portage. FFmpeg is optional:
with `media-video/ffmpeg` installed, the app uses it to merge video and audio, otherwise it
downloads its own copy when needed.

The files here are generated from `packaging/gentoo` in the main repository by
`scripts/gentoo-overlay.mjs`; change them there.
