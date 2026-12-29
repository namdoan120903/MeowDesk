#!/bin/bash
# Makes a package that installs with a double click on Ubuntu, Linux Mint and Debian.
# Usage: packaging/linux/build-deb.sh <program> <result.deb>
set -euo pipefail

program=$(realpath "$1")
result=$(realpath -m "$2")
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
root=$work/root

install -Dm755 "$program" "$root/usr/bin/meodesk"
install -Dm644 packaging/linux/meodesk.desktop "$root/usr/share/applications/meodesk.desktop"
install -Dm644 assets/icon.svg "$root/usr/share/icons/hicolor/scalable/apps/meodesk.svg"
install -Dm644 LICENSE "$root/usr/share/doc/meowdesk/copyright"
install -Dm644 assets/fonts/OFL.txt "$root/usr/share/doc/meowdesk/Fredoka-OFL.txt"
install -Dm755 packaging/linux/postinst "$root/DEBIAN/postinst"
install -Dm755 packaging/linux/prerm "$root/DEBIAN/prerm"

# Finds the libraries that the program needs, and their oldest versions that work.
mkdir "$work/debian"
echo 'Source: meowdesk' > "$work/debian/control"
libraries=$(cd "$work" && dpkg-shlibdeps -O root/usr/bin/meodesk | sed -n 's/^shlibs:Depends=//p')
[ -n "$libraries" ]

cat > "$root/DEBIAN/control" <<CONTROL
Package: meowdesk
Version: $version
Architecture: amd64
Maintainer: Nam Doan <namdoan120903@users.noreply.github.com>
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: $libraries, procps
Section: misc
Priority: optional
Homepage: https://github.com/namdoan120903/MeowDesk
Description: Tiny desk cats that react to your keyboard and mouse
 The cats type when you type, chase your mouse, and nap when you are away.
CONTROL

mkdir -p "$(dirname "$result")"
# Older systems cannot read the default compression of newer ones.
dpkg-deb --root-owner-group -Zxz --build "$root" "$result"
