EAPI=8

inherit optfeature unpacker xdg

DESCRIPTION="Fast multi-connection, media and torrent download manager"
HOMEPAGE="https://github.com/Multron-Community/Multron-Download-Manager"
RELEASE_URI="https://github.com/Multron-Community/Multron-Download-Manager/releases/download/v${PV}"
SRC_URI="
	amd64? ( ${RELEASE_URI}/Multron.Download.Manager_${PV}_amd64.deb )
	arm64? ( ${RELEASE_URI}/Multron.Download.Manager_${PV}_arm64.deb )
"
S="${WORKDIR}"

LICENSE="GPL-3+"
LICENSE+="
	0BSD Apache-2.0 Apache-2.0-with-LLVM-exceptions BSD BSD-2 Boost-1.0 CC0-1.0
	CDLA-Permissive-2.0 ISC LGPL-2.1+ MIT MIT-0 MPL-2.0 Unicode-3.0 Unlicense ZLIB
	BZIP2
"
SLOT="0"
KEYWORDS="-* ~amd64 ~arm64"
RESTRICT="mirror strip"

RDEPEND="
	app-misc/ca-certificates
	dev-libs/glib:2
	dev-libs/libayatana-appindicator
	media-libs/gstreamer:1.0
	net-libs/libsoup:3.0
	net-libs/webkit-gtk:4.1
	sys-apps/dbus
	sys-libs/glibc
	x11-libs/cairo
	x11-libs/gdk-pixbuf:2
	x11-libs/gtk+:3
	x11-misc/xdg-utils
"
BDEPEND="$(unpacker_src_uri_depends)"

QA_PREBUILT="*"

src_install() {
	cp -a usr "${ED}/" || die
	fperms 0755 /usr/bin/multron-download-manager
}

pkg_postinst() {
	xdg_pkg_postinst
	optfeature "merging video and audio with the system FFmpeg (otherwise the app downloads its own copy)" media-video/ffmpeg
}
