#!/bin/sh
# Builds the Arch package from packaging/arch/PKGBUILD in an archlinux container: `make arch` locally, the release
# workflow in CI. SRC is the repository (read only), DIST where the package goes, VERSION the version from
# Cargo.toml; OWNER (a user id) gets the package when set. The tarball is `git archive HEAD`: committed work only.
set -eu

SRC=${SRC:-/src}
DIST=${DIST:-/dist}
: "${VERSION:?VERSION is required}"

pacman -Syu --noconfirm --needed base-devel git sudo rust clang libadwaita gtk4 gstreamer gst-plugins-base \
    gst-plugins-base-libs gst-plugins-good gst-plugins-bad gst-plugin-pipewire gst-plugin-gtk4 pipewire
id builder >/dev/null 2>&1 || useradd -m builder
rm -rf /home/builder/pkg
cp -r "$SRC/packaging/arch" /home/builder/pkg
git config --global --add safe.directory "$SRC"
git -C "$SRC" archive --prefix="castrel-$VERSION/" -o "/home/builder/pkg/castrel-$VERSION.tar.gz" HEAD
chown -R builder /home/builder/pkg
# makepkg refuses to run as root. PKGEXT: Arch Linux ARM's makepkg.conf writes .pkg.tar.xz; the release ships .zst.
sudo -u builder sh -c 'cd ~/pkg && PKGEXT=.pkg.tar.zst makepkg --noconfirm'
mkdir -p "$DIST"
cp /home/builder/pkg/*.pkg.tar.zst "$DIST/"
if [ -n "${OWNER:-}" ]; then chown "$OWNER" "$DIST"/*.pkg.tar.zst; fi
