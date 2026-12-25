FROM public.ecr.aws/docker/library/fedora:43
RUN dnf install -y -q --setopt=install_weak_deps=False xorg-x11-server-Xvfb xorg-x11-xauth dbus-daemon webkit2gtk4.1 webkitgtk6.0 libayatana-appindicator-gtk3 gstreamer1-plugins-good python3 python3-jeepney procps-ng polkit openssl openssl-libs librsvg2 xdg-utils && dnf clean all
