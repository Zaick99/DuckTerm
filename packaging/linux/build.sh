#!/bin/sh
# dist/DuckTerm-<versione>-linux-<arch>.{tar.gz,deb} da target/release/DuckTerm.
set -eu
cd "$(dirname "$0")/../.."
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
deb=$(dpkg --print-architecture)
arch=$(uname -m)
root=target/deb
rm -rf "$root"; mkdir -p dist "$root/DEBIAN"
install -Dm755 target/release/DuckTerm "$root/usr/bin/DuckTerm"
ln -s DuckTerm "$root/usr/bin/duckterm"
install -Dm644 packaging/linux/net.zaick.DuckTerm.desktop "$root/usr/share/applications/net.zaick.DuckTerm.desktop"
for s in 48 128 256; do install -Dm644 assets/linux/$s.png "$root/usr/share/icons/hicolor/${s}x$s/apps/duckterm.png"; done
install -Dm644 LICENSE "$root/usr/share/doc/duckterm/copyright"
cat THIRD-PARTY-NOTICES.md >> "$root/usr/share/doc/duckterm/copyright"
cat > "$root/DEBIAN/control" <<C
Package: duckterm
Version: $v
Architecture: $deb
Maintainer: Zaick <203880658+Zaick99@users.noreply.github.com>
Section: net
Priority: optional
Depends: libc6, libudev1, libgl1, libegl1, libxkbcommon0, libxkbcommon-x11-0, libx11-6, libx11-xcb1, libxcursor1, libxi6
Recommends: libwayland-client0, libwayland-egl1
Homepage: https://github.com/Zaick99/DuckTerm
Description: terminal, SSH, Telnet and serial client with a post-quantum vault
C
dpkg-deb --root-owner-group --build "$root" "dist/DuckTerm-$v-linux-$deb.deb" >/dev/null
tar -C "$root/usr" --owner=0 --group=0 --transform "s,^\.,DuckTerm-$v," -czf "dist/DuckTerm-$v-linux-$arch.tar.gz" .
