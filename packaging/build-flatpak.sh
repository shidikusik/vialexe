#!/bin/sh
set -eu

if [ "$#" -ne 2 ]; then
    printf 'Usage: %s PATH_TO_VIALEXE OUTPUT.flatpak\n' "$0" >&2
    exit 2
fi

binary=$(realpath "$1")
destination=$(realpath -m "$2")
packaging=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
app_id=io.github.shidikusik.Vialexe
staging=$(mktemp -dt vialexe-flatpak.XXXXXXXX)
trap 'rm -rf -- "$staging"' EXIT
trap 'exit 1' HUP INT TERM

build=$staging/build
install -Dm755 "$binary" "$build/files/bin/vialexe"
install -Dm644 "$packaging/$app_id.desktop" "$build/files/share/applications/$app_id.desktop"
install -Dm644 "$packaging/icon.png" "$build/files/share/icons/hicolor/128x128/apps/$app_id.png"
mkdir -p "$build/var"

cat > "$build/metadata" <<EOF
[Application]
name=$app_id
runtime=org.gnome.Platform/x86_64/51
sdk=org.gnome.Sdk/x86_64/51
EOF

flatpak build-finish --command=vialexe --share=network --share=ipc \
    --socket=wayland --socket=fallback-x11 --socket=pulseaudio --device=dri \
    --allow=devel --allow=multiarch --allow=per-app-dev-shm \
    --env=GSK_RENDERER=cairo \
    --filesystem=home:ro --filesystem=/run/media:ro --filesystem=/media:ro "$build"
flatpak build-export --arch=x86_64 "$staging/repo" "$build" stable
flatpak build-bundle --arch=x86_64 --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
    "$staging/repo" "$destination" "$app_id" stable
